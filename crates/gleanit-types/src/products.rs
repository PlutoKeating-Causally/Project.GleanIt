//! 「接你的产品」这一块：后台程序写好现状与按钮，各个界面照着画。

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductAct {
    /// 登录账号，之后才有「接上」。
    Login,
    /// 接上，或接着上次没接完的。
    Connect,
    /// 授权到期了，重新同意一次。
    Renew,
    /// 核对六位数。
    Link,
    Same,
    Different,
    Pause,
    Resume,
    Disconnect,
    /// 不等了。
    Cancel,
    /// 只清掉这台机器上的。
    Forget,
    /// 只是打开一个地址，不必告诉后台程序。
    Open,
}

/// 一个按钮。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductButton {
    pub act: ProductAct,
    pub label: String,
    /// `open` 要打开的地址。
    pub url: Option<String>,
}

/// 一款产品的一行。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductRow {
    pub product: String,
    pub name: String,
    /// 右上角的两三个字。
    pub state: String,
    /// 正常接着：状态用平常的颜色；否则用提醒的颜色。没接的时候两样都不是。
    pub connected: bool,
    pub note: String,
    /// 要核对的六位数。
    pub code: Option<String>,
    /// 上一步没成的原因。
    pub problem: Option<String>,
    pub buttons: Vec<ProductButton>,
    /// 在等你或等对方：界面隔两秒再问一次。
    pub waiting: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductsView {
    pub products: Vec<ProductRow>,
    /// 刚按下的按钮要界面去打开的地址。
    pub open: Option<String>,
}
