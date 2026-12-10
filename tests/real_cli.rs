//! Calls the real `npx skills` (network and Node.js needed), read-only:
//! `cargo test --test real_cli -- --ignored`.

use skills_desk::cli::{self, Scope};

#[test]
#[ignore]
fn reads_agents_and_repo_skills_from_the_real_package() {
    let (catalog, _) = cli::agents(&Scope::Global).expect("agents");
    assert!(
        catalog.supported.len() > 10,
        "{} agents",
        catalog.supported.len()
    );
    assert!(catalog.supported.iter().any(|a| a.id == "claude-code"));
    println!("detected: {:?}", catalog.detected);

    let (skills, _) = cli::source_skills("vercel-labs/agent-skills").expect("resolve");
    assert!(skills.iter().any(|s| s.name == "web-design-guidelines"));
    assert!(skills.iter().all(|s| s.description.is_some()));
    println!("{} skills in vercel-labs/agent-skills", skills.len());

    let (preview, _) = cli::preview("vercel-labs/agent-skills@web-design-guidelines").expect("use");
    assert!(preview.description.is_some());
    assert!(preview.body.contains("# Web Interface Guidelines"));
    println!("preview notes: {:?}", preview.notes);
}
