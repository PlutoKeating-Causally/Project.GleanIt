//! 读公网上的一页：只许 https，拒绝指向本机与内网的地址，大小有上限，跳转每一跳都重新核对。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use gleanit_types::{GleanItError, Result};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Url};

const MAX_REDIRECTS: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(20);
const NOT_PUBLIC: &str = "这个地址指向本机或内网，不读";

fn failed(detail: impl Into<String>) -> GleanItError {
    GleanItError::StorageError {
        detail: detail.into(),
    }
}

/// 这个地址是不是公网上的。
#[must_use]
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

const fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // 198.18.0.0/15 不拒：本机的透明代理用它代指公网域名，真正的内网不会用这一段。
    !(a == 0
        || a >= 224
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_documentation()
        || (a == 100 && b & 0xc0 == 64)
        || (a == 192 && b == 0 && c == 0))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    let embedded = |high: u16, low: u16| {
        let ([a, b], [c, d]) = (high.to_be_bytes(), low.to_be_bytes());
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match (a, b) {
        // 里面裹着 IPv4 的几种写法，按里面的算。
        (0, 0) if [c, d, e] == [0; 3] && f == 0xffff => embedded(g, h),
        (0x64, 0xff9b) if [c, d, e, f] == [0; 4] => embedded(g, h),
        (0x2002, _) => embedded(b, c),
        // Teredo 与文档示例。
        (0x2001, 0 | 0xdb8) => false,
        // 其余只认全球单播。
        _ => a & 0xe000 == 0x2000,
    }
}

/// 解析之后只留公网地址，连接用的就是核对过的这几个。
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<SocketAddr> = found.filter(|addr| is_public(addr.ip())).collect();
            if public.is_empty() {
                return Err(NOT_PUBLIC.into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

fn checked(url: &str) -> Result<Url> {
    let url = Url::parse(url.trim()).map_err(|_| failed("这不是一个完整的网址"))?;
    if url.scheme() != "https" {
        return Err(failed("只读 https 开头的地址"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(failed("网址里不能带用户名和密码"));
    }
    let host = url.host_str().unwrap_or_default();
    let literal = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
    if host.is_empty() || host == "localhost" || literal.is_some_and(|ip| !is_public(ip)) {
        return Err(failed(NOT_PUBLIC));
    }
    Ok(url)
}

/// 核对一个网址能不能读，并写成规整的样子。
pub fn check_url(url: &str) -> Result<String> {
    checked(url).map(String::from)
}

/// 网址里的主机名。
#[must_use]
pub fn host_of(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(String::from)
}

/// 读到的一页。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// 跳转之后真正读到的地址。
    pub url: String,
    pub status: u16,
    pub body: Vec<u8>,
}

pub struct PublicWeb {
    http: Client,
    #[cfg(feature = "product-test-support")]
    through: Option<SocketAddr>,
}

impl PublicWeb {
    pub fn new() -> Result<Self> {
        Ok(Self {
            http: Client::builder()
                .tls_backend_preconfigured(crate::endpoint::build_rustls_client_config(&[])?)
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .no_proxy()
                .dns_resolver(PublicOnly)
                .user_agent(concat!("GleanIt/", env!("CARGO_PKG_VERSION")))
                .timeout(TIMEOUT)
                .build()
                .map_err(|_| failed("网络客户端没有准备好"))?,
            #[cfg(feature = "product-test-support")]
            through: None,
        })
    }

    /// 测试用：网址照样核对，请求改发给回环上的替身，原来的主机名放在 `x-test-host`。
    #[cfg(feature = "product-test-support")]
    pub fn for_loopback(addr: SocketAddr) -> Result<Self> {
        Ok(Self {
            through: Some(addr),
            ..Self::new()?
        })
    }

    fn request(&self, url: &Url) -> reqwest::RequestBuilder {
        #[cfg(feature = "product-test-support")]
        if let Some(addr) = self.through {
            let query = url.query().map_or_else(String::new, |q| format!("?{q}"));
            return self
                .http
                .get(format!("http://{addr}{}{query}", url.path()))
                .header("x-test-host", url.host_str().unwrap_or_default());
        }
        self.http.get(url.clone())
    }

    /// 读一页。跟着跳转走，每一跳都重新核对。
    pub async fn get(&self, url: &str, max_bytes: usize) -> Result<Page> {
        let mut url = checked(url)?;
        for _ in 0..=MAX_REDIRECTS {
            let response = send(self.request(&url)).await?;
            let next = response
                .headers()
                .get("location")
                .filter(|_| response.status().is_redirection())
                .and_then(|to| to.to_str().ok());
            let Some(next) = next else {
                return page(&url, response, max_bytes).await;
            };
            let next = url
                .join(next)
                .map_err(|_| failed("跳转到了一个读不懂的地址"))?;
            url = checked(next.as_str())?;
        }
        Err(failed("跳转次数太多"))
    }

    /// 带着凭据读一个固定的接口。不跟跳转：凭据不能被带到别处去。
    pub async fn get_api(
        &self,
        url: &str,
        token: &str,
        headers: &[(&'static str, &'static str)],
        max_bytes: usize,
    ) -> Result<Page> {
        let url = checked(url)?;
        let bearer = zeroize::Zeroizing::new(format!("Bearer {token}"));
        let mut value = reqwest::header::HeaderValue::from_str(&bearer)
            .map_err(|_| failed("令牌的格式不对"))?;
        value.set_sensitive(true);
        let mut request = self.request(&url).header("authorization", value);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        page(&url, send(request).await?, max_bytes).await
    }
}

async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
    request.send().await.map_err(|error| {
        let mut cause: Option<&dyn std::error::Error> = Some(&error);
        while let Some(error) = cause {
            if error.to_string() == NOT_PUBLIC {
                return failed(NOT_PUBLIC);
            }
            cause = error.source();
        }
        failed(if error.is_timeout() {
            "对方太久没有回答"
        } else {
            "连不上这个地址"
        })
    })
}

async fn page(url: &Url, mut response: reqwest::Response, max_bytes: usize) -> Result<Page> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| failed("内容没有传完就断了"))?
    {
        if chunk.len() > max_bytes - body.len() {
            return Err(failed("内容太大，没有读"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Page {
        url: url.to_string(),
        status: response.status().as_u16(),
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::{PublicOnly, PublicWeb, check_url, is_public};
    use reqwest::dns::Resolve as _;
    use std::net::IpAddr;

    #[test]
    fn only_public_addresses_are_read() -> Result<(), Box<dyn std::error::Error>> {
        for ip in [
            "1.1.1.1",
            "93.184.215.14",
            "198.18.0.7",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
        ] {
            assert!(is_public(ip.parse::<IpAddr>()?), "{ip}");
        }
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.1.1",
            "192.0.2.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fd00::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:192.168.1.1",
            "64:ff9b::7f00:1",
            "2002:c0a8:101::1",
            "::7f00:1",
        ] {
            assert!(!is_public(ip.parse::<IpAddr>()?), "{ip}");
        }
        Ok(())
    }

    #[test]
    fn addresses_that_reach_inside_are_refused_before_any_request() {
        for url in [
            "http://example.com/feed",
            "https://127.0.0.1/",
            "https://2130706433/",
            "https://0x7f.1/",
            "https://[::1]/",
            "https://[::ffff:10.0.0.1]/",
            "https://localhost/",
            "https://name:word@example.com/",
            "file:///etc/passwd",
            "不是网址",
        ] {
            assert!(check_url(url).is_err(), "{url}");
        }
        assert!(check_url("https://example.com/feed.xml").is_ok());
    }

    #[test]
    fn a_name_that_resolves_to_this_machine_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        assert!(
            runtime
                .block_on(PublicOnly.resolve("localhost".parse()?))
                .is_err()
        );
        let refused = runtime.block_on(PublicWeb::new()?.get("https://localhost./", 10));
        assert!(refused.is_err());
        Ok(())
    }
}
