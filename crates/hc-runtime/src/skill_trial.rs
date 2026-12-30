//! 依頼文ごとに、AI がどの Skill を選ぶかを試す。
//!
//! Skill は実行しない。Claude Code が見せるのと同じ名前と説明の一覧だけを渡し、選ぶ名前を答えさせる。
//! `claude -p` にはツールもリポジトリも渡さない。

use crate::ai_runner::run_claude_json_without_tools;
use anyhow::Result;
use hc_core::i18n::{Locale, tr_loc};
use hc_core::ir::ModelChoice;
use hc_core::skill_trigger::ListedSkill;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

/// 同時に起動する `claude` の数。
const PARALLEL: usize = 4;
const TRIAL_TIMEOUT: Duration = Duration::from_secs(90);
/// 1 件も成功しないまま、この回数続けて失敗したら残りをやめる（未ログインなど）。
const GIVE_UP_AFTER: usize = 3;

/// 1 回の評価。依頼文どうしが影響しないよう、1 回に 1 件だけ尋ねる。
#[derive(Debug, Clone)]
pub struct Trial {
    /// 一覧の内容を表す値（`hc_core::skill_trigger::Side::fingerprint`）
    pub fingerprint: String,
    pub skills: Arc<Vec<ListedSkill>>,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrialEvent {
    /// `skills` は選ばれた順。どれも選ばなければ空
    Result { fingerprint: String, prompt: String, skills: Vec<String>, model: Option<String> },
    /// 答えを得られなかった。「選ばれなかった」には数えない
    Failed { fingerprint: String, prompt: String, message: String },
    Done,
    Error { message: String },
}

/// 結果を 1 件ずつ `tx` へ流す。受け手がいなくなったら、起動中の `claude` も止める。
pub async fn run_trials(trials: Vec<Trial>, model: ModelChoice, tx: &mpsc::Sender<TrialEvent>, locale: Locale) {
    let ask = move |t: Trial| {
        let model = model.clone();
        async move { ask_claude(&t, &model, locale).await }
    };
    tokio::select! {
        _ = tx.closed() => {}
        _ = run_with(trials, ask, tx) => {}
    }
}

async fn run_with<F, Fut>(trials: Vec<Trial>, ask: F, tx: &mpsc::Sender<TrialEvent>)
where
    F: Fn(Trial) -> Fut,
    Fut: Future<Output = Result<(Vec<String>, Option<String>)>> + Send + 'static,
{
    let mut queue = trials.into_iter();
    // 破棄すると実行中のタスクも止まり、`kill_on_drop` で子プロセスが終わる
    let mut running = JoinSet::new();
    let (mut failures, mut succeeded) = (0, false);
    loop {
        while running.len() < PARALLEL {
            let Some(t) = queue.next() else { break };
            let answer = ask(t.clone());
            running.spawn(async move { (t, answer.await) });
        }
        let Some(done) = running.join_next().await else { break };
        let Ok((Trial { fingerprint, prompt, .. }, answer)) = done else { continue };
        let event = match answer {
            Ok((skills, model)) => {
                succeeded = true;
                TrialEvent::Result { fingerprint, prompt, skills, model }
            }
            Err(e) => {
                failures += 1;
                let message = format!("{e:#}");
                if !succeeded && failures >= GIVE_UP_AFTER {
                    let _ = tx.send(TrialEvent::Error { message }).await;
                    return;
                }
                TrialEvent::Failed { fingerprint, prompt, message }
            }
        };
        if tx.send(event).await.is_err() {
            return;
        }
    }
    let _ = tx.send(TrialEvent::Done).await;
}

#[derive(Deserialize)]
struct Answer {
    skills: Vec<String>,
}

async fn ask_claude(t: &Trial, model: &ModelChoice, locale: Locale) -> Result<(Vec<String>, Option<String>)> {
    if t.skills.is_empty() {
        // 選べる Skill がなければ、尋ねるまでもない
        return Ok((Vec::new(), None));
    }
    let label = tr_loc(locale, "Skill の選択の評価", "The skill trial");
    let schema = answer_schema(&t.skills);
    let reply = run_claude_json_without_tools(&build_prompt(t), &schema, model, TRIAL_TIMEOUT, label, locale).await?;
    let mut picked: Vec<String> = Vec::new();
    for name in serde_json::from_str::<Answer>(&reply.json)?.skills {
        if t.skills.iter().any(|s| s.name == name) && !picked.contains(&name) {
            picked.push(name);
        }
    }
    Ok((picked, reply.model))
}

fn answer_schema(skills: &[ListedSkill]) -> String {
    let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
    json!({
        "type": "object",
        "required": ["skills"],
        "properties": { "skills": { "type": "array", "items": { "type": "string", "enum": names } } }
    })
    .to_string()
}

/// 期待する結果は渡さない。渡すと、それに合わせた答えになってしまう。
fn build_prompt(t: &Trial) -> String {
    let list: String = t
        .skills
        .iter()
        .map(|s| if s.description.is_empty() { format!("- {}\n", s.name) } else { format!("- {}: {}\n", s.name, s.description) })
        .collect();
    format!(
        "You are working as a coding agent in a repository. Before you act on a user request, you check whether one of the available skills matches it. If one does, you invoke that skill first. If none matches, you work without a skill.\n\n\
         <available_skills>\n{list}</available_skills>\n\n\
         <user_request>\n{}\n</user_request>\n\n\
         Which skills would you invoke for this request? Return their names, the one you would invoke first at the top. Return an empty list if you would invoke none. Do not carry out the request.",
        t.prompt
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn trials(prompts: &[&str]) -> Vec<Trial> {
        let skill = |name: &str, description: &str| ListedSkill {
            name: name.into(),
            path: String::new(),
            description: description.into(),
        };
        let skills = Arc::new(vec![skill("db", "Changes tables"), skill("ship", "")]);
        let make = |p: &&str| Trial { fingerprint: "f".into(), skills: skills.clone(), prompt: p.to_string() };
        prompts.iter().map(make).collect()
    }

    async fn collect<F, Fut>(trials: Vec<Trial>, ask: F) -> Vec<TrialEvent>
    where
        F: Fn(Trial) -> Fut,
        Fut: Future<Output = Result<(Vec<String>, Option<String>)>> + Send + 'static,
    {
        let (tx, mut rx) = mpsc::channel(64);
        run_with(trials, ask, &tx).await;
        drop(tx);
        let mut out = Vec::new();
        while let Some(e) = rx.recv().await {
            out.push(e);
        }
        out
    }

    #[test]
    fn 一覧と依頼文だけを渡す() {
        let t = &trials(&["列を足して"])[0];
        let p = build_prompt(t);
        assert!(p.contains("- db: Changes tables\n- ship\n") && p.contains("列を足して"));
        assert!(answer_schema(&t.skills).contains(r#""enum":["db","ship"]"#));
    }

    #[tokio::test]
    async fn 一部の失敗は残りを止めず_選ばれなかった回とは分ける() {
        let events = collect(trials(&["a", "bad", "c", "d", "e"]), |t| async move {
            if t.prompt == "bad" {
                tokio::time::sleep(Duration::from_millis(30)).await;
                bail!("timeout");
            }
            Ok((vec!["db".into()], Some("m".into())))
        })
        .await;
        assert_eq!(events.len(), 6);
        assert_eq!(events.last(), Some(&TrialEvent::Done));
        assert_eq!(events.iter().filter(|e| matches!(e, TrialEvent::Failed { .. })).count(), 1);
    }

    #[tokio::test]
    async fn 始めから失敗が続けば残りを起動しない() {
        let started = Arc::new(AtomicUsize::new(0));
        let count = started.clone();
        let events = collect(trials(&["x"; 40]), move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            async { bail!("not logged in") }
        })
        .await;
        assert_eq!(events.last(), Some(&TrialEvent::Error { message: "not logged in".into() }));
        assert!(started.load(Ordering::SeqCst) <= PARALLEL + GIVE_UP_AFTER);
    }
}
