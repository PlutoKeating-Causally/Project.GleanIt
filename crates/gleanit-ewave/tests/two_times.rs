#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! 得知的时间与事情本身的时间分开：过去的安排不再当成将来，换了说法之后仍答得出「那时候」。

use std::collections::BTreeMap;
use std::error::Error;

use gleanit_ewave::{
    AssemblyRequest, Authority, BudgetProfile, Conscience, ContextAssembler, FocusConfig,
    GraphOptions, InjectionSurface, MemoryEntry, MemoryKind, Mutability, ProvenanceRecord,
    SerpentineGraph, as_of, parse_day, search_memories,
};

type TestResult = Result<(), Box<dyn Error>>;

const DAY: u64 = 86_400_000;

fn day(text: &str) -> Result<u64, Box<dyn Error>> {
    Ok(parse_day(text).ok_or("日期")?)
}

fn told(id: &str, content: &str, on: &str) -> Result<MemoryEntry, Box<dyn Error>> {
    let at_ms = day(on)?;
    Ok(MemoryEntry {
        id: String::from(id),
        kind: MemoryKind::Fact,
        topic: None,
        content: String::from(content),
        about: vec![String::from("user")],
        salience: 0.9,
        evidence_count: 1,
        constant: false,
        untrusted: false,
        muted: false,
        pressure_flags: Vec::new(),
        authority: Authority::Memory,
        mutability: Mutability::memory_free(),
        valid_from_ms: at_ms,
        invalid_at_ms: None,
        happens_from_ms: None,
        happens_until_ms: None,
        triggers: Vec::new(),
        provenance: ProvenanceRecord {
            written_by: String::from("owner"),
            at_ms,
            source_event_ids: Vec::new(),
            model: None,
            supersedes: None,
            dependencies: Vec::new(),
        },
    })
}

fn knowing(memories: Vec<MemoryEntry>) -> Conscience {
    Conscience {
        schema_version: String::from("ewave-conscience/v1"),
        root_directives: Vec::new(),
        operator_directives: Vec::new(),
        identity: Vec::new(),
        values: Vec::new(),
        relationships: Vec::new(),
        memories,
        focus: FocusConfig::default(),
        grants_given: Vec::new(),
        grants_received: Vec::new(),
        episodes: Vec::new(),
        peer_links: BTreeMap::new(),
        pending_disclosures: Vec::new(),
    }
}

fn answers(conscience: &Conscience, on: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let then = as_of(conscience, day(on)? / DAY, |ms| ms / DAY);
    Ok(search_memories(&then, "用户在哪里工作", 9)
        .into_iter()
        .map(|memory| memory.content)
        .collect())
}

#[test]
fn an_interview_ahead_is_told_as_past_the_day_after() -> TestResult {
    let mut interview = told("m", "周宁去星桥公司面试", "2026-10-15")?;
    interview.happens_from_ms = Some(day("2026-10-22")?);
    interview.happens_until_ms = interview.happens_from_ms;
    let mut conscience = knowing(vec![interview]);
    let mut graph = SerpentineGraph::new(GraphOptions::default())?;
    let brought = |conscience: &Conscience, graph: &SerpentineGraph, on: &str| {
        let mut request = AssemblyRequest::new(BudgetProfile::Standard, day(on)?);
        request.surface = InjectionSurface::HostSession;
        request.query = Some(String::from("周宁去星桥公司面试怎么样"));
        Ok::<_, Box<dyn Error>>(
            ContextAssembler::assemble(conscience, graph, &request)?.volatile_user_tail,
        )
    };
    let before = brought(&conscience, &graph, "2026-10-20")?;
    assert!(
        before.contains("将要发生（2 天后，2026-10-22）"),
        "{before}"
    );
    let after = brought(&conscience, &graph, "2026-10-23")?;
    assert!(after.contains("已经发生（1 天前，2026-10-22）"), "{after}");
    assert!(!after.contains("将要发生"), "{after}");

    // 从检索图里找到的同一条也一样写明。
    graph.align_with_conscience(&conscience, day("2026-10-15")?)?;
    let after = brought(&conscience, &graph, "2026-10-23")?;
    assert!(after.contains("已经发生（1 天前，2026-10-22）"), "{after}");

    // 有始有终的事过了日子就是不成立。
    conscience.memories[0].happens_from_ms = Some(day("2026-10-01")?);
    let over = brought(&conscience, &graph, "2026-10-23")?;
    assert!(over.contains("已经不成立（1 天前结束"), "{over}");
    Ok(())
}

#[test]
fn after_a_move_only_the_new_place_is_true_but_last_month_is_still_known() -> TestResult {
    let mut beijing = told("w", "用户在北京工作", "2026-09-10")?;
    let mut shanghai = told("w", "用户搬去上海工作", "2026-10-10")?;
    // 两种接替都要认得：沿用编号、旧版改名；另起编号。
    for (old_id, new_id) in [("w@1", "w"), ("w", "w-2")] {
        beijing.id = String::from(old_id);
        beijing.invalid_at_ms = Some(day("2026-10-10")?);
        shanghai.id = String::from(new_id);
        shanghai.provenance.supersedes = Some(String::from("w"));
        let conscience = knowing(vec![beijing.clone(), shanghai.clone()]);
        let now: Vec<String> = search_memories(&conscience, "用户在哪里工作", 9)
            .into_iter()
            .map(|memory| memory.content)
            .collect();
        assert_eq!(now, ["用户搬去上海工作"]);
        assert_eq!(answers(&conscience, "2026-09-30")?, ["用户在北京工作"]);
        assert_eq!(answers(&conscience, "2026-10-10")?, ["用户搬去上海工作"]);
        assert!(answers(&conscience, "2026-09-01")?.is_empty(), "还不知道");
    }

    // 说好从哪天起的，以那天为界，不以得知的那天为界。
    shanghai.happens_from_ms = Some(day("2026-10-20")?);
    let conscience = knowing(vec![beijing.clone(), shanghai]);
    assert_eq!(answers(&conscience, "2026-10-15")?, ["用户在北京工作"]);
    assert_eq!(answers(&conscience, "2026-10-20")?, ["用户搬去上海工作"]);

    // 没有接替、只是不成立了的，到那天为止。
    beijing.happens_until_ms = Some(day("2026-10-05")?);
    let conscience = knowing(vec![beijing]);
    assert_eq!(answers(&conscience, "2026-10-05")?, ["用户在北京工作"]);
    assert!(answers(&conscience, "2026-10-06")?.is_empty());
    Ok(())
}

#[test]
fn an_entry_without_dates_is_written_as_before_and_extra_fields_are_skipped() -> TestResult {
    let plain = told("m", "用户在北京工作", "2026-09-10")?;
    let mut written = serde_json::to_value(&plain)?;
    assert!(
        !written.to_string().contains("happens"),
        "没有时间就和以前写的一字不差: {written}"
    );
    // 旧版本读新条目，和现在读一个还不认识的字段是同一回事。
    written["a_field_from_the_future"] = serde_json::json!(1);
    assert_eq!(serde_json::from_value::<MemoryEntry>(written)?, plain);
    Ok(())
}
