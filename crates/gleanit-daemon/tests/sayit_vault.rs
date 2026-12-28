#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! SayIt 账号加密之后：本机核对六位数、作为一台设备加入，再打开记录。
//!
//! 假服务照 SayIt `docs/READ_API.md` §3.8 传话；放行的是用真的保险箱库做的「用户原来那台设备」。

mod common;
#[path = "common/product_loopback.rs"]
mod product;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use causally_vault::{
    Condition, JoinApproval, Key, Kind, Past, Remote, Served, Session, State, Store,
};
use gleanit_crypto::hex_encode;
use gleanit_daemon::{IpcClient, IpcRequest};
use gleanit_ewave::{BranchOptions, GraphOptions, ObserveOptions, SerpentineGraph};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

type TestResult = Result<(), Box<dyn Error>>;
type Shared<T> = Arc<Mutex<T>>;

const SESSION: &str = "s-1";
const WORDS: &str = "周末去河边出摊卖咖啡";

fn lock<T>(shared: &Shared<T>) -> Result<MutexGuard<'_, T>, std::io::Error> {
    shared.lock().map_err(|_| std::io::Error::other("锁中毒"))
}

#[derive(Default)]
struct Cloud {
    directory: Value,
    past: Vec<Past>,
    join: Value,
    commit: String,
    changes: Vec<Value>,
    rev: u64,
    snapshots: BTreeMap<String, Vec<u8>>,
    words: Map<String, Value>,
    /// 代号的对照表，封好的。
    masks: Value,
    cursors: Vec<u64>,
}

/// 用户原来那台设备看到的云端。
struct Wire(Shared<Cloud>);

impl Remote for Wire {
    type Error = std::io::Error;

    fn get(&mut self, _: Option<&str>, _: u64) -> Result<Served, Self::Error> {
        let cloud = lock(&self.0)?;
        Ok(Served {
            directory: cloud.directory.clone(),
            etag: Some(format!(
                "\"{}.{}\"",
                cloud.directory["gen"], cloud.directory["seq"]
            )),
            never_used: cloud.directory.is_null(),
            past: cloud.past.clone(),
        })
    }

    fn put(
        &mut self,
        directory: &Value,
        _: &Condition,
        _: Option<&str>,
        past: Option<&[Past]>,
    ) -> Result<bool, Self::Error> {
        let mut cloud = lock(&self.0)?;
        cloud.directory = directory.clone();
        cloud.past.extend_from_slice(past.unwrap_or_default());
        Ok(true)
    }
}

struct Nowhere;
impl Store for Nowhere {
    type Error = std::io::Error;
    fn write(&mut self, _: Option<&[u8]>) -> Result<(), Self::Error> {
        Ok(())
    }
}

type Phone = Session<Wire, Nowhere>;

/// 用户的手机：首建保险箱。
fn phone(cloud: &Shared<Cloud>) -> Result<Phone, Box<dyn Error>> {
    lock(cloud)?.directory = Value::Null;
    let mut phone = Session::start(
        Key::generate(Kind::Device)?,
        product::SUB,
        "android",
        None,
        Wire(cloud.clone()),
        Nowhere,
    )?;
    let state = phone.load().map_err(|e| format!("{e:?}"))?;
    assert_eq!(state, State::None);
    phone.create("我的手机").map_err(|e| format!("{e:?}"))?;
    Ok(phone)
}

fn serve(cloud: Shared<Cloud>) -> std::io::Result<product::Server> {
    product::Server::new(move |method, path, body, metadata| {
        let Ok(mut cloud) = cloud.lock() else {
            return product::response(500, json!({}));
        };
        let body: Value = serde_json::from_slice(body).unwrap_or_default();
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let after: u64 = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("after="))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        match (method, path) {
            ("GET", "/v1/me") => product::response(200, product::me(metadata, cloud.rev)),
            ("GET", "/v1/changes") => product::response(
                200,
                json!({"changes": cloud.changes.iter().filter(|c| c["rev"].as_u64() > Some(after)).collect::<Vec<_>>(), "next": cloud.rev, "head_rev": cloud.rev}),
            ),
            ("GET", "/v1/keys/directory") => product::response(
                200,
                json!({"sub": product::SUB, "directory": cloud.directory, "past": cloud.past, "history": "used"}),
            ),
            ("GET", "/v1/keys/joins") => product::response(200, json!({"joins": [cloud.join]})),
            ("POST", "/v1/keys/joins") => {
                cloud.commit = body["commit"].as_str().unwrap_or_default().to_owned();
                let id = uuid::Uuid::new_v4().to_string();
                cloud.join = json!({"id": id, "state": "requested", "name": body["name"], "b": null, "T": null});
                product::response(201, json!({"id": id, "expires_at": 0}))
            }
            ("POST", step) if step.ends_with("/reveal") => {
                cloud.join["state"] = "revealed".into();
                cloud.join["pk"] = body["pk"].clone();
                cloud.join["a"] = body["a"].clone();
                product::response(200, json!({"id": cloud.join["id"]}))
            }
            ("POST", step) if step.ends_with("/deny") => {
                cloud.join["state"] = "denied".into();
                product::response(200, json!({"id": cloud.join["id"]}))
            }
            ("PUT", _) => {
                cloud.cursors.push(body["rev"].as_u64().unwrap_or_default());
                product::response(200, json!({"rev": body["rev"]}))
            }
            ("GET", path) => {
                let sha = path.trim_start_matches("/v1/snapshots/");
                if let Some(sha) = sha.strip_suffix("/words") {
                    assert!(cloud.snapshots.contains_key(sha));
                    return product::response(200, json!({"words": cloud.words}));
                }
                match cloud.snapshots.get(sha) {
                    Some(bytes) => ("200 OK".to_owned(), bytes.clone()),
                    None => product::response(404, json!({"error": "not_found"})),
                }
            }
            _ => product::response(404, json!({"error": "not_found"})),
        }
    })
}

/// 一条记录的快照；`phone` 有值时照保险箱的样子：字换成标记，向量是占位的。
fn publish(cloud: &Shared<Cloud>, phone: Option<&Phone>, said: &str) -> TestResult {
    publish_in(cloud, phone, SESSION, said)
}

fn publish_in(
    cloud: &Shared<Cloud>,
    phone: Option<&Phone>,
    session: &str,
    said: &str,
) -> TestResult {
    let mut graph = SerpentineGraph::new(GraphOptions {
        name: Some(format!("sayit:{session}")),
        emb_model_id: String::from("sayit-embed-64d-v1"),
        emb_dim: 64,
        auto_split: false,
        ..GraphOptions::default()
    })?;
    let mut parent = None;
    for (role, text) in [
        ("project", "工作项目"),
        ("record", "记录说明"),
        ("section", "章节正文"),
    ] {
        let node = graph.add_branch(BranchOptions {
            id: Some(format!("{role}_{session}")),
            label: Some(String::from(text)),
            text: Some(String::from(text)),
            data: Some(json!({ "role": role, "sessionId": session })),
            parent,
            ..BranchOptions::default()
        })?;
        parent = Some(node.id);
    }
    graph.add(
        json!({ "role": "fact", "sessionId": session }),
        ObserveOptions {
            id: Some(format!("fact_{session}")),
            text: Some(String::from(said)),
            parent,
            ..ObserveOptions::default()
        },
    )?;
    let mut raw = serde_json::to_value(graph.to_snapshot_with_emb_meta())?;
    raw["meta"]["handoff_version"] = "2.1".into();
    let mut words = Map::new();
    if let Some(phone) = phone {
        let id = uuid::Uuid::new_v4().to_string();
        let mut texts = Vec::new();
        for node in raw["nodes"].as_array_mut().into_iter().flatten() {
            for key in ["text", "label"] {
                if let Some(text) = node[key].as_str() {
                    texts.push(String::from(text));
                    node[key] = format!("vlt1:{id}#{};", texts.len() - 1).into();
                }
            }
            for key in ["embedding", "centroid"] {
                if node[key].is_array() {
                    node[key] = json!([1]);
                }
            }
        }
        raw["meta"] = json!({"emb_model_id": null, "emb_dim": 0, "handoff_version": "2.1", "sealed": "causally.vault.v1"});
        // 服务端封字时不带作者标记。
        let plain = json!({"d": texts, "r": lock(cloud)?.masks}).to_string();
        let vault = phone.vault()?;
        let library = vault.library(causally_vault::Product::Sayit);
        let sealed =
            causally_vault::seal(&format!("sayit/words/{id}"), plain.as_bytes(), &[*library])?;
        words.insert(id, serde_json::from_slice(&sealed)?);
    }
    let bytes = serde_json::to_vec(&raw)?;
    let sha = hex_encode(&Sha256::digest(&bytes));
    let mut cloud = lock(cloud)?;
    cloud.rev += 1;
    let known = cloud.changes.iter().any(|c| c["session_id"] == session);
    cloud.changes.retain(|c| c["session_id"] != session);
    let change = json!({
        "op": if known { "edited" } else { "sealed" }, "rev": cloud.rev,
        "user_hash": "abc123", "slice_id": "2026-W52", "session_id": session,
        "snapshot_sha256": sha, "compiled_at": 1_798_000_000_000_u64,
    });
    cloud.changes.push(change);
    cloud.snapshots = BTreeMap::from([(sha, bytes)]);
    cloud.words = words;
    Ok(())
}

/// 在 SayIt 里删掉那条记录。
fn delete(cloud: &Shared<Cloud>) -> TestResult {
    let mut cloud = lock(cloud)?;
    cloud.rev += 1;
    let gone = json!({
        "op": "deleted", "rev": cloud.rev,
        "user_hash": "abc123", "slice_id": "2026-W52", "session_id": SESSION,
    });
    cloud.changes.retain(|c| c["session_id"] != SESSION);
    cloud.changes.push(gone);
    Ok(())
}

fn ask(client: &IpcClient, request: Value) -> Result<Value, Box<dyn Error>> {
    let request: IpcRequest = serde_json::from_value(request)?;
    Ok(serde_json::to_value(client.call(&request)?)?)
}

fn pull(client: &IpcClient) -> Result<Value, Box<dyn Error>> {
    ask(client, json!({"method": "say_it_pull"}))
}

/// 回答他看着的那一组数。
fn say(client: &IpcClient, act: &str, code: &Value) -> Result<Value, Box<dyn Error>> {
    ask(
        client,
        json!({"method": "sea_product_act", "params": {"product": "sayit", "act": act, "code": code}}),
    )
}

fn act(client: &IpcClient, act: &str) -> Result<Value, Box<dyn Error>> {
    ask(
        client,
        json!({"method": "sea_product_act", "params": {"product": "sayit", "act": act}}),
    )
}

/// SayIt 那一行，等到它成了要的样子。
fn until(
    client: &IpcClient,
    what: &str,
    ready: impl Fn(&Value) -> bool,
) -> Result<Value, Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let view = ask(client, json!({"method": "sea_products"}))?;
        let row = view["data"]["products"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["product"] == "sayit"))
            .cloned()
            .unwrap_or_default();
        if ready(&row) {
            return Ok(row);
        }
        if Instant::now() > deadline {
            return Err(format!("一直没有等到「{what}」：{row}").into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn graph_json(home: &Path) -> Result<Value, Box<dyn Error>> {
    let state: Value =
        serde_json::from_slice(&fs::read(home.join("identity/sovereign_state.json"))?)?;
    let raw = state["graph_json_v2"]
        .as_str()
        .ok_or_else(|| Box::<dyn Error>::from("主权状态缺少 graph_json_v2"))?;
    Ok(serde_json::from_str(raw)?)
}

fn everything(home: &Path) -> Result<String, Box<dyn Error>> {
    Ok(graph_json(home)?.to_string())
}

/// 有没有一条往事写着这句话。
fn remembered(client: &IpcClient, said: &str) -> Result<bool, Box<dyn Error>> {
    let view = ask(client, json!({"method": "sea_memories", "params": {}}))?;
    assert_ne!(view["kind"], "error", "{view}");
    Ok(view["data"]["items"].to_string().contains(said))
}

/// 手机上看到请求，点同意，等本机揭开；两边的数要一样。
fn meet(
    cloud: &Shared<Cloud>,
    phone: &mut Phone,
    client: &IpcClient,
) -> Result<(JoinApproval, Value), Box<dyn Error>> {
    let commit = lock(cloud)?.commit.clone();
    let mut approval = phone.answer_join(&commit).map_err(|e| format!("{e:?}"))?;
    let (b, t) = approval.reply();
    {
        let mut cloud = lock(cloud)?;
        cloud.join["b"] = b.into();
        cloud.join["T"] = t.into();
        cloud.join["state"] = "nonced".into();
    }
    let row = until(client, "六位数", |row| row["code"].is_string())?;
    let join = lock(cloud)?.join.clone();
    let code = approval.verify(
        join["pk"].as_str().unwrap_or_default(),
        join["a"].as_str().unwrap_or_default(),
    )?;
    assert_eq!(row["code"], code);
    Ok((approval, row["code"].clone()))
}

fn open_it(cloud: &Shared<Cloud>, phone: &mut Phone, client: &IpcClient) -> TestResult {
    act(client, "link")?;
    until(client, "等手机同意", |row| row["waiting"] == true)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock(cloud)?.join["state"] != "requested" {
        assert!(Instant::now() < deadline, "没有发起加入");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (mut approval, code) = meet(cloud, phone, client)?;
    say(client, "same", &code)?;
    approval.confirm()?;
    phone
        .approve(&approval, "linux", "GleanIt")
        .map_err(|e| format!("{e:?}"))?;
    lock(cloud)?.join["state"] = "approved".into();
    until(client, "已接上", |row| row["state"] == "已接上")?;
    Ok(())
}

/// 打开之后后台自己接着读，等它读到这里。
fn read_up_to(cloud: &Shared<Cloud>, rev: u64) -> TestResult {
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock(cloud)?.cursors.last() != Some(&rev) {
        assert!(Instant::now() < deadline, "打开之后没有接着读");
        std::thread::sleep(Duration::from_millis(50));
    }
    // 上报游标之后还有收尾，等它放开。
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}

#[test]
fn an_encrypted_account_is_read_only_after_the_digits_are_compared() -> TestResult {
    let home = common::temp_root("sayit-vault-open")?;
    let cloud: Shared<Cloud> = Arc::default();
    let server = serve(cloud.clone())?;
    let mut mine = phone(&cloud)?;
    // 点了锁上、还没到时候：目录已经有了，内容还是明文，照读。
    publish(&cloud, None, "锁上之前说的")?;
    let (mut daemon, client) = product::start(&home, &server)?;
    product::connect(&home, &client, json!({"project_ids": null}));
    assert_eq!(pull(&client)?["data"]["added"], 1);
    until(&client, "已接上", |row| row["state"] == "已接上")?;

    publish(&cloud, Some(&mine), WORDS)?;
    let refused = pull(&client)?;
    assert_eq!(refused["kind"], "error", "{refused}");
    let row = until(&client, "要核对", |row| row["state"] == "要核对")?;
    assert_eq!(row["buttons"][0]["act"], "link");
    assert_eq!(lock(&cloud)?.cursors.last(), Some(&1), "没读到就不推进");
    assert!(everything(&home)?.contains("锁上之前说的"));

    open_it(&cloud, &mut mine, &client)?;
    read_up_to(&cloud, 2)?;
    let graph = everything(&home)?;
    assert!(graph.contains(WORDS));
    assert!(!graph.contains("vlt1:"));

    // 重启之后不必再核对。
    drop(client);
    daemon.shutdown()?;
    let (mut daemon, client) = product::start(&home, &server)?;
    publish(&cloud, Some(&mine), "第二天又说了一句")?;
    assert_eq!(pull(&client)?["data"]["updated"], 1);
    assert!(everything(&home)?.contains("第二天又说了一句"));

    // 清空重来：旧目录没了，回到明文照读；再锁上是另一套钥匙，重新核对一次。
    lock(&cloud)?.directory = Value::Null;
    publish(&cloud, None, "清空之后说的")?;
    assert_eq!(pull(&client)?["data"]["updated"], 1);
    let mut again = phone(&cloud)?;
    publish(&cloud, Some(&again), "重新锁上之后说的")?;
    assert_eq!(pull(&client)?["kind"], "error");
    open_it(&cloud, &mut again, &client)?;
    read_up_to(&cloud, 5)?;
    let after = pull(&client)?;
    assert_eq!(after["kind"], "say_it_pull", "{after}");
    assert!(everything(&home)?.contains("重新锁上之后说的"));

    // 断开：钥匙与目录的副本一起放下。
    assert!(home.join("sayit/vault.json").exists());
    product::call(&client, json!({"action": "forget"}));
    assert!(!home.join("sayit/vault.json").exists());
    drop(client);
    daemon.shutdown()?;
    Ok(())
}

#[test]
fn different_digits_or_walking_away_opens_nothing() -> TestResult {
    let home = common::temp_root("sayit-vault-different")?;
    let cloud: Shared<Cloud> = Arc::default();
    let server = serve(cloud.clone())?;
    let mut mine = phone(&cloud)?;
    publish(&cloud, Some(&mine), WORDS)?;
    let (mut daemon, client) = product::start(&home, &server)?;
    product::connect(&home, &client, json!({"project_ids": null}));
    assert_eq!(pull(&client)?["kind"], "error");

    act(&client, "link")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock(&cloud)?.join["state"] != "requested" {
        assert!(Instant::now() < deadline, "没有发起加入");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (_, old) = meet(&cloud, &mut mine, &client)?;
    say(&client, "different", &old)?;
    let row = until(&client, "说清原因", |row| row["problem"].is_string())?;
    assert_eq!(row["state"], "要核对");
    assert_eq!(lock(&cloud)?.join["state"], "denied");

    act(&client, "link")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock(&cloud)?.join["state"] != "requested" {
        assert!(Instant::now() < deadline, "没有再发起");
        std::thread::sleep(Duration::from_millis(20));
    }
    // 停在旧数字上的那句「一样」，不能算到新的一次上。
    for code in [&old, &Value::Null] {
        assert_eq!(say(&client, "same", code)?["kind"], "error");
    }
    let (_, new) = meet(&cloud, &mut mine, &client)?;
    assert_ne!(old, new);
    assert_eq!(say(&client, "same", &old)?["kind"], "error");
    let row = until(&client, "还在等回答", |row| row["waiting"] == true)?;
    assert_eq!(row["code"], new);
    act(&client, "cancel")?;
    assert_eq!(say(&client, "same", &new)?["kind"], "error");
    let row = until(&client, "能重新核对", |row| row["waiting"] == false)?;
    assert_eq!(row["buttons"][0]["act"], "link");
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock(&cloud)?.join["state"] != "denied" {
        assert!(Instant::now() < deadline, "不等了却没有告诉那边");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(pull(&client)?["kind"], "error");
    assert!(lock(&cloud)?.cursors.is_empty());
    drop(client);
    daemon.shutdown()?;
    Ok(())
}

#[test]
fn codes_turn_back_into_words_only_with_the_table_the_owner_wrote() -> TestResult {
    const MAP: &str = "sayit/redaction/account/map";
    let home = common::temp_root("sayit-vault-masks")?;
    let cloud: Shared<Cloud> = Arc::default();
    let server = serve(cloud.clone())?;
    let mut mine = phone(&cloud)?;
    let (mut daemon, client) = product::start(&home, &server)?;
    product::connect(&home, &client, json!({"project_ids": null}));

    let table = json!({
        "v": "gleanit.redaction.table.v1",
        "values": {"NAME_1": "林晚", "ADDRESS_1": "中山路 88 号"},
        "secrets": {"SECRET_1": "sunny-day-2026"},
    });
    let written = mine.vault()?.write(MAP, &table, 1)?;
    lock(&cloud)?.masks = written.clone();
    publish(
        &cloud,
        Some(&mine),
        "⟦NAME_1⟧周六去[address_1]，门口的密码是⟦SECRET_1⟧",
    )?;
    assert_eq!(pull(&client)?["kind"], "error");
    open_it(&cloud, &mut mine, &client)?;
    read_up_to(&cloud, 1)?;
    let graph = everything(&home)?;
    assert!(graph.contains("林晚周六去中山路 88 号，门口的密码是sunny-day-2026"));
    assert!(!graph.contains("NAME_1"));

    // 表不是用户的设备写的、位置不对、版本不认识：代号留着，这一条照收。
    let plain = json!({"d": table, "r": null}).to_string();
    let forged = {
        let vault = mine.vault()?;
        let library = vault.library(causally_vault::Product::Sayit);
        causally_vault::seal(MAP, plain.as_bytes(), &[*library])?
    };
    let elsewhere = mine
        .vault()?
        .write("sayit/redaction/other/map", &table, 2)?;
    let newer = mine.vault()?.write(
        MAP,
        &json!({"v": "gleanit.redaction.table.v9", "values": {"NAME_1": "林晚"}, "secrets": {}}),
        2,
    )?;
    for (day, masks) in [serde_json::from_slice(&forged)?, elsewhere, newer]
        .into_iter()
        .enumerate()
    {
        lock(&cloud)?.masks = masks;
        let said = format!("⟦NAME_1⟧第 {day} 天又说了一句");
        publish(&cloud, Some(&mine), &said)?;
        assert_eq!(pull(&client)?["data"]["updated"], 1);
        assert!(everything(&home)?.contains(&said));
    }
    drop(client);
    daemon.shutdown()?;
    Ok(())
}

#[test]
fn deletions_arrive_even_while_the_words_are_still_locked() -> TestResult {
    let home = common::temp_root("sayit-vault-deleted")?;
    let cloud: Shared<Cloud> = Arc::default();
    let server = serve(cloud.clone())?;
    let mut mine = phone(&cloud)?;
    publish(&cloud, None, "后来删掉的这一句")?;
    let (mut daemon, client) = product::start(&home, &server)?;
    product::connect(&home, &client, json!({"project_ids": null}));
    assert_eq!(pull(&client)?["data"]["added"], 1);

    // 锁着的那条修订更早，删除在它后面。
    publish_in(&cloud, Some(&mine), "s-2", WORDS)?;
    delete(&cloud)?;
    assert_eq!(pull(&client)?["kind"], "error");
    assert!(!everything(&home)?.contains("后来删掉的这一句"));
    assert_eq!(lock(&cloud)?.cursors.last(), Some(&1), "没读完就不推进");
    assert_eq!(pull(&client)?["kind"], "error");

    open_it(&cloud, &mut mine, &client)?;
    read_up_to(&cloud, 3)?;
    let graph = everything(&home)?;
    assert!(graph.contains(WORDS));
    assert!(!graph.contains("后来删掉的这一句"));

    // 在那边找回来：重新成为一条往事。
    publish(&cloud, Some(&mine), "又找回来的这一句")?;
    assert_eq!(pull(&client)?["data"]["added"], 1);
    assert!(remembered(&client, "又找回来的这一句")?);
    drop(client);
    daemon.shutdown()?;
    Ok(())
}

/// 一条记录写成往事之后，同一次拉取里后面那条读不了；它在那边删掉、又找回来，还得是一条往事。
#[test]
fn a_record_deleted_after_a_broken_pull_can_come_back() -> TestResult {
    let home = common::temp_root("sayit-vault-broken-pull")?;
    let cloud: Shared<Cloud> = Arc::default();
    let server = serve(cloud.clone())?;
    let mine = phone(&cloud)?;
    let (mut daemon, client) = product::start(&home, &server)?;
    product::connect(&home, &client, json!({"project_ids": null}));
    publish(&cloud, None, "先写成往事的这一句")?;
    let first = lock(&cloud)?.snapshots.clone();
    publish_in(&cloud, Some(&mine), "s-2", WORDS)?;
    lock(&cloud)?.snapshots.extend(first);
    assert_eq!(pull(&client)?["kind"], "error");
    assert!(remembered(&client, "先写成往事的这一句")?);

    delete(&cloud)?;
    assert_eq!(pull(&client)?["kind"], "error");
    assert!(!remembered(&client, "先写成往事的这一句")?);

    lock(&cloud)?.changes.retain(|c| c["session_id"] == SESSION);
    publish(&cloud, None, "又找回来的这一句")?;
    assert_eq!(pull(&client)?["data"]["added"], 1);
    assert!(remembered(&client, "又找回来的这一句")?);
    drop(client);
    daemon.shutdown()?;
    Ok(())
}
