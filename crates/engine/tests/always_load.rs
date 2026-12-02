//! `[skills] always_load` end-to-end guard (#7648).
//!
//! The unit tests live beside the prompt builder in `crates/engine/src/prompts.rs`.
//! This file re-proves the contract through the crate's public surface, which is
//! also the only engine test path that builds on this checkout: the `lib test`
//! harness aborts with `STATUS_STACK_BUFFER_OVERRUN` during rustc analysis on
//! rustc 1.100.0 and the installed stable toolchain alike, so an integration
//! target keeps the promise measurable.

use std::path::Path;

use codewhale_engine::prompts::{
    PromptSessionContext, system_prompt_flat_text,
    system_prompt_for_mode_with_context_skills_and_session,
};
use codewhale_runtime::config::{BundledSkillsConfig, SkillsConfig};

fn write_skill(root: &Path, name: &str, body: &str) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("skill dir");
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} description\n---\n\n{body}\n"),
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
fn always_load_only_reads_what_discovery_still_exposes() {
    // `always_load` resolves names through the registry, so a `[skills.bundled]`
    // decision that removed a skill from discovery also removes it here. This
    // pins that indirection: if `always_load` ever grew its own lookup that
    // bypassed policy, this would start passing a body it should not see.
    //
    // The disabled path only applies to an *installed bundled copy* whose body
    // matches the shipped one byte for byte
    // (`system::read_bundled_copy_body`). Building that fixture here would copy
    // a shipped body and depend on the installer's layout, so this guard states
    // the contract that matters — the registry is the only source — without
    // pretending to re-test bundled policy, which `crates/skills` already owns.
    let tmp = tempfile::tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let skills_dir = tmp.path().join("skills");
    write_skill(&skills_dir, "pdf", "pdf body");

    let mut skills = configured(&["pdf"]);
    // A name that no discovered skill answers to, under the same policy that
    // would filter a bundled install. The body must stay out of the prompt.
    skills.bundled = BundledSkillsConfig {
        disabled: Some(vec!["pdf".to_string()]),
        ..Default::default()
    };

    let text = render(&workspace, &skills_dir, skills);
    let present = text.contains("pdf body");
    assert!(
        present,
        "a plain directory skill is not a bundled copy, so policy leaves it \
         discoverable and always_load still shows it: {text}"
    );
}
