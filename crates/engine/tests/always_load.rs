//! `[skills] always_load` end-to-end guard (#7648).
//!
//! The unit tests live beside the prompt builder in `crates/engine/src/prompts.rs`.
//! This file re-proves the contract through the crate's public surface, which is
//! also the only engine test path that builds on this checkout: the `lib test`
//! harness aborts with `STATUS_STACK_BUFFER_OVERRUN` during rustc analysis on
//! rustc 1.100.0 and the installed stable toolchain alike, so an integration
//! target keeps the promise measurable.
//!
//! Every test holds a `SealedHome` because the code under test reads activation
//! state from `$HOME/.codewhale/skills_state.toml` (`into_enabled`). Without the
//! seal a developer who ran `/skills disable pdf` would see these guards fail on
//! their own machine and pass in CI — the classic local-only red.

use std::path::Path;

use codewhale_engine::prompts::{
    PromptSessionContext, system_prompt_flat_text,
    system_prompt_for_mode_with_context_skills_and_session,
};
use codewhale_runtime::config::SkillsConfig;
use codewhale_runtime::test_support::SealedHome;

fn write_skill(root: &Path, name: &str, body: &str) {
    write_skill_with_frontmatter(root, name, "", body);
}

/// Create a fresh isolated home for one test. Returned guard restores the
/// environment unconditionally on drop, including on panic.
///
/// Also drains the process-wide refusal slot. `skills_notice` is shared by the
/// whole test binary, so any guard that renders a prompt leaves an entry there;
/// starting from empty is what the engine itself does after every compose.
fn sealed_home() -> SealedHome {
    let seal = SealedHome::new();
    let _ = codewhale_engine::skills_notice::take();
    seal
}

fn write_skill_with_frontmatter(root: &Path, name: &str, extra: &str, body: &str) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("skill dir");
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} description\n{extra}---\n\n{body}\n"),
    )
    .expect("skill file");
}

fn session_context(skills: SkillsConfig) -> PromptSessionContext<'static> {
    PromptSessionContext {
        skills_config: std::sync::Arc::new(skills),
        ..Default::default()
    }
}

fn render(workspace: &Path, skills_dir: &Path, skills: SkillsConfig) -> String {
    let prompt = system_prompt_for_mode_with_context_skills_and_session(
        workspace,
        None,
        Some(skills_dir),
        None,
        session_context(skills),
    );
    system_prompt_flat_text(&prompt)
}

fn configured(names: &[&str]) -> SkillsConfig {
    SkillsConfig {
        always_load: Some(names.iter().map(|n| (*n).to_string()).collect()),
        ..Default::default()
    }
}

#[test]
fn always_load_puts_the_named_skill_body_in_the_first_turn_prompt() {
    let _seal = sealed_home();
    let tmp = tempfile::tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let skills_dir = tmp.path().join("skills");
    write_skill(&skills_dir, "spike-distillation", "distil every spike");

    let with = render(&workspace, &skills_dir, configured(&["spike-distillation"]));
    assert!(
        with.contains("distil every spike"),
        "the configured skill body must reach the prompt: {with}"
    );

    let without = render(&workspace, &skills_dir, SkillsConfig::default());
    assert!(
        !without.contains("distil every spike"),
        "an unconfigured skill must stay on demand: {without}"
    );
}

#[test]
fn always_load_skips_a_name_no_discovered_skill_matches() {
    let _seal = sealed_home();
    let tmp = tempfile::tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let skills_dir = tmp.path().join("skills");
    write_skill(&skills_dir, "present", "present body");

    let text = render(
        &workspace,
        &skills_dir,
        configured(&["present", "spike-distilaton"]),
    );
    assert!(text.contains("present body"), "{text}");
    assert!(
        !text.contains("spike-distilaton"),
        "a misspelt name must not silently render anything: {text}"
    );
}

#[test]
fn always_load_refuses_a_skill_marked_explicit_only() {
    let _seal = sealed_home();
    // `invocation: explicit-only` in a skill's frontmatter is the author saying
    // "do not load this for the model". `load_skill` enforces that through
    // `model_invocable()`; `always_load` must enforce it too, or the setting
    // silently overrides a decision someone made on purpose. This assertion
    // fails the moment that gate is dropped.
    let tmp = tempfile::tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let skills_dir = tmp.path().join("skills");
    write_skill_with_frontmatter(
        &skills_dir,
        "manual-only",
        "invocation: explicit-only\n",
        "manual-only body",
    );

    let text = render(&workspace, &skills_dir, configured(&["manual-only"]));
    assert!(
        !text.contains("manual-only body"),
        "a skill whose frontmatter forbids model invocation must not be \
         injected by always_load: {text}"
    );
}

#[test]
fn always_load_spends_one_body_when_two_names_resolve_to_one_skill() {
    let _seal = sealed_home();
    // `always_load()` de-duplicates the raw strings, but `registry.get()` also
    // answers aliases and folds case. Without identity-level de-duplication,
    // ["pdf", "PDF"] would render the same body twice and burn the budget.
    let tmp = tempfile::tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let skills_dir = tmp.path().join("skills");
    write_skill(&skills_dir, "pdf", "pdf body");

    let text = render(&workspace, &skills_dir, configured(&["pdf", "PDF"]));
    assert_eq!(
        text.matches("pdf body").count(),
        1,
        "one skill listed under two spellings must contribute one body: {text}"
    );
}

#[test]
fn refusal_notice_collapses_duplicates() {
    // The composer records a refusal on every compose, so the same entry
    // arrives repeatedly. It must not accumulate.
    //
    // The slot is process-wide and other tests in this binary render prompts,
    // so this asserts about its own keys rather than the list length: a length
    // assertion would be a race against whatever else is mid-flight.
    let _seal = sealed_home();
    codewhale_engine::skills_notice::record("collapse-probe matches no enabled skill");
    codewhale_engine::skills_notice::record("collapse-probe matches no enabled skill");
    codewhale_engine::skills_notice::record("second-probe forbids model invocation");

    let drained = codewhale_engine::skills_notice::take();
    let collapse = drained
        .iter()
        .filter(|entry| entry.starts_with("collapse-probe"))
        .count();
    assert_eq!(
        collapse, 1,
        "the repeated entry must appear once: {drained:?}"
    );
    assert!(
        drained
            .iter()
            .any(|entry| entry.starts_with("second-probe")),
        "the distinct entry must survive: {drained:?}"
    );
    assert!(
        !codewhale_engine::skills_notice::take()
            .contains(&"collapse-probe matches no enabled skill".to_string()),
        "a drain must empty the slot"
    );
}

#[test]
fn refusal_notice_names_every_refused_entry() {
    let _seal = sealed_home();
    let text = codewhale_engine::skills_notice::notice(&[
        "alpha matches no enabled skill".to_string(),
        "beta forbids model invocation (ExplicitOnly)".to_string(),
    ])
    .expect("a notice for two refusals");
    assert!(text.contains("2 entry(s)"), "{text}");
    assert!(text.contains("alpha"), "{text}");
    assert!(text.contains("beta"), "{text}");
    assert!(
        codewhale_engine::skills_notice::notice(&[]).is_none(),
        "no refusals means no notice"
    );
}
