use gitai_core::{
    ArchitectureReport, DecisionStatus, FailOn, FindingStats, GuardDecision, GuardReport, Location,
    ScanReport, Severity, SuggestFixReport, Vulnerability,
};
use serde_json::json;

#[test]
fn guard_report_json_roundtrip_is_stable() {
    let findings = vec![Vulnerability {
        id: "G-002".to_string(),
        severity: Severity::High,
        title: "Possible secret in code".to_string(),
        description: "Detected keyword 'password'.".to_string(),
        remediation: "Move secrets to env vars.".to_string(),
        location: Location { file: "src/main.rs".to_string(), line: 12 },
    }];

    let stats = FindingStats { critical: 0, high: 1, medium: 0, low: 0, total: 1 };
    let scan = ScanReport {
        engine: "native+mock".to_string(),
        used_fallback: true,
        fallback_reason: Some("opengrep unavailable".to_string()),
        files: vec!["src/main.rs".to_string()],
        findings: findings.clone(),
        suppressed: Vec::new(),
        stats: stats.clone(),
    };

    let decision = GuardDecision {
        status: DecisionStatus::Block,
        fail_on: FailOn::High,
        stats: stats.clone(),
        reason: "highest severity reaches fail_on=High".to_string(),
    };

    let report = GuardReport {
        version: "0.1.0".to_string(),
        root: "/repo".to_string(),
        changed_files: vec!["src/main.rs".to_string()],
        scanned_files: vec!["src/main.rs".to_string()],
        scan,
        architecture: Some(ArchitectureReport { summary: "ok".to_string(), payload: json!({}) }),
        requirements: None,
        suggest_fix: Some(SuggestFixReport { summary: "ok".to_string(), payload: json!({}) }),
        decision,
        warnings: vec!["warn".to_string()],
    };

    let json_str = serde_json::to_string(&report).unwrap();
    let decoded: GuardReport = serde_json::from_str(&json_str).unwrap();

    assert_eq!(decoded.version, report.version);
    assert_eq!(decoded.root, report.root);
    assert_eq!(decoded.changed_files, report.changed_files);
    assert_eq!(decoded.scan.engine, report.scan.engine);
    assert_eq!(decoded.scan.stats, report.scan.stats);
    assert_eq!(decoded.scan.findings, findings);
    assert_eq!(decoded.decision.status, report.decision.status);
    assert_eq!(decoded.decision.fail_on, report.decision.fail_on);
}
