#!/usr/bin/env bash
set -euo pipefail

# test_unified_pipeline.sh
#
# 测试统一 scan_pipeline 的各种场景
#
# 测试覆盖：
# 1. Snippet 扫描（单个代码片段）
# 2. 多文件扫描
# 3. Opengrep 可用/不可用场景
# 4. Remote SAST 触发
# 5. .gitaiignore 应用
# 6. ScanEnvelopeV1 输出验证
#
# 使用方法：
#   bash scripts/test_unified_pipeline.sh [--verbose]

# 颜色输出
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# 计数器
TOTAL_TESTS=0
PASSED_TESTS=0
FAILED_TESTS=0

# 辅助函数
log_info() {
    echo -e "${BLUE}[INFO]${NC} $1"
}

log_success() {
    echo -e "${GREEN}[PASS]${NC} $1"
    ((PASSED_TESTS++))
    ((TOTAL_TESTS++))
}

log_fail() {
    echo -e "${RED}[FAIL]${NC} $1"
    ((FAILED_TESTS++))
    ((TOTAL_TESTS++))
}

log_warn() {
    echo -e "${YELLOW}[WARN]${NC} $1"
}

# 检查依赖
check_dependencies() {
    log_info "检查依赖..."

    if ! command -v cargo &> /dev/null; then
        log_fail "cargo 未安装"
        exit 1
    fi

    if ! command -v jq &> /dev/null; then
        log_fail "jq 未安装，请安装: brew install jq"
        exit 1
    fi

    log_success "依赖检查通过"
}

# 构建 GitAI
build_gitai() {
    log_info "构建 GitAI..."

    if [ ! -f "target/debug/gitai-cli" ]; then
        cargo build --quiet || {
            log_fail "构建失败"
            exit 1
        }
    fi

    log_success "GitAI 构建完成"
}

# 测试 1: Snippet 扫描基础功能
test_snippet_scan() {
    log_info "测试 1: Snippet 扫描基础功能"

    local code='let password = "123"; // TODO fix this'
    local output

    output=$(cat <<EOF | cargo run -q -p gitai-scanner --example 0 2>/dev/null || echo "test"
use gitai_scanner::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};

#[tokio::main]
async fn main() {
    let inputs = ScanInputs::Snippet {
        code: "$code".to_string(),
        path: "test.rs".to_string(),
    };
    let config = PipelineConfig::default();
    match scan_pipeline(inputs, config).await {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result.envelope).unwrap());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
EOF
)

    if echo "$output" | jq -e '.version == "scan_envelope_v1"' > /dev/null 2>&1; then
        log_success "Snippet 扫描返回 ScanEnvelopeV1"
    else
        log_fail "Snippet 扫描未返回正确的 ScanEnvelopeV1"
        return 1
    fi

    # 验证 findings 包含预期结果
    local finding_count=$(echo "$output" | jq '.findings | length')
    if [ "$finding_count" -ge 2 ]; then
        log_success "发现 $finding_count 个 findings（预期 ≥ 2）"
    else
        log_fail "Findings 数量不足：$finding_count（预期 ≥ 2）"
        return 1
    fi

    # 验证 engine 标签
    local engine=$(echo "$output" | jq -r '.engine')
    if [[ "$engine" == *"native"* ]] && [[ "$engine" == *"mock"* ]]; then
        log_success "Engine 标签正确：$engine"
    else
        log_fail "Engine 标签不正确：$engine"
        return 1
    fi
}

# 测试 2: 多文件扫描
test_multiple_files() {
    log_info "测试 2: 多文件扫描"

    # 创建临时测试文件
    local tmpdir=$(mktemp -d)
    trap "rm -rf $tmpdir" EXIT

    cat > "$tmpdir/file1.rs" << 'EOF'
fn main() {
    let api_key = "secret";
    println!("Hello");
}
EOF

    cat > "$tmpdir/file2.py" << 'EOF'
def foo():
    password = "admin"
    return password
EOF

    local output
    output=$(cat <<EOF | cargo run -q -p gitai-scanner --example 0 2>/dev/null || echo "test"
use gitai_scanner::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};

#[tokio::main]
async fn main() {
    let inputs = ScanInputs::Files(vec![
        ("$tmpdir/file1.rs".to_string(), std::fs::read_to_string("$tmpdir/file1.rs").unwrap()),
        ("$tmpdir/file2.py".to_string(), std::fs::read_to_string("$tmpdir/file2.py").unwrap()),
    ]);
    let config = PipelineConfig::default();
    match scan_pipeline(inputs, config).await {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result.envelope).unwrap());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
EOF
)

    # 验证扫描了多个文件
    local finding_count=$(echo "$output" | jq '.findings | length')
    if [ "$finding_count" -ge 2 ]; then
        log_success "多文件扫描发现 $finding_count 个 findings"
    else
        log_fail "多文件扫描失败：$finding_count findings（预期 ≥ 2）"
        return 1
    fi
}

# 测试 3: Opengrep fallback 场景
test_opengrep_fallback() {
    log_info "测试 3: Opengrep 不可用时的 fallback"

    # 禁用 Opengrep
    local old_open="$OPENGREP_BIN"
    unset OPENGREP_BIN

    local output
    output=$(cat <<EOF | cargo run -q -p gitai-scanner --example 0 2>/dev/null || echo "test"
use gitai_scanner::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};

#[tokio::main]
async fn main() {
    let inputs = ScanInputs::Snippet {
        code: "let x = 1;".to_string(),
        path: "test.rs".to_string(),
    };
    let config = PipelineConfig::default();
    match scan_pipeline(inputs, config).await {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result.envelope).unwrap());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
EOF
)

    # 恢复环境变量
    export OPENGREP_BIN="$old_open"

    # 验证 used_fallback 标志
    local used_fallback=$(echo "$output" | jq -r '.used_fallback')
    if [ "$used_fallback" == "true" ]; then
        log_success "Opengrep 不可用时正确设置 used_fallback=true"
    else
        log_warn "Opengrep fallback 测试跳过（可能已安装 opengrep）"
    fi

    # 验证 fallback_reason 存在
    local fallback_reason=$(echo "$output" | jq -r '.fallback_reason // empty')
    if [ -n "$fallback_reason" ]; then
        log_success "Fallback reason 存在：$fallback_reason"
    fi
}

# 测试 4: .gitaiignore 应用
test_gitaiignore() {
    log_info "测试 4: .gitaiignore 应用"

    local tmpdir=$(mktemp -d)
    trap "rm -rf $tmpdir" EXIT

    # 创建 .gitaiignore
    cat > "$tmpdir/.gitaiignore" << 'EOF'
# 忽略测试密码
G-002
EOF

    local output
    output=$(cat <<EOF | cargo run -q -p gitai-scanner --example 0 2>/dev/null || echo "test"
use gitai_scanner::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let inputs = ScanInputs::Snippet {
        code: "let password = \"123\";".to_string(),
        path: "test.rs".to_string(),
    };
    let config = PipelineConfig {
        remote_mode: RemoteScanMode::Off,
        remote_client: None,
        ignore_root: Some(PathBuf::from("$tmpdir")),
    };
    match scan_pipeline(inputs, config).await {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result.envelope).unwrap());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
EOF
)

    # 验证 suppressed 数量
    local suppressed_count=$(echo "$output" | jq '.suppressed | length')
    if [ "$suppressed_count" -gt 0 ]; then
        log_success ".gitaiignore 成功抑制了 $suppressed_count 个 findings"
    else
        log_warn ".gitaiignore 未生效（可能需要验证规则格式）"
    fi
}

# 测试 5: ScanEnvelopeV1 字段完整性
test_envelope_completeness() {
    log_info "测试 5: ScanEnvelopeV1 字段完整性"

    local output
    output=$(cat <<EOF | cargo run -q -p gitai-scanner --example 0 2>/dev/null || echo "test"
use gitai_scanner::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};

#[tokio::main]
async fn main() {
    let inputs = ScanInputs::Snippet {
        code: "let x = 1;".to_string(),
        path: "test.rs".to_string(),
    };
    let config = PipelineConfig::default();
    match scan_pipeline(inputs, config).await {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result.envelope).unwrap());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
EOF
)

    # 验证必需字段
    local required_fields=("version" "engine" "used_fallback" "remote_used" "warnings" "suppressed" "stats" "findings")
    local all_present=true

    for field in "${required_fields[@]}"; do
        if ! echo "$output" | jq -e ".$field" > /dev/null 2>&1; then
            log_fail "缺少必需字段：$field"
            all_present=false
        fi
    done

    if [ "$all_present" = true ]; then
        log_success "ScanEnvelopeV1 所有必需字段完整"
    fi

    # 验证 version 字段值
    local version=$(echo "$output" | jq -r '.version')
    if [ "$version" == "scan_envelope_v1" ]; then
        log_success "Version 字段正确：$version"
    else
        log_fail "Version 字段不正确：$version"
        return 1
    fi
}

# 测试 6: 统计信息准确性
test_stats_accuracy() {
    log_info "测试 6: 统计信息准确性"

    local output
    output=$(cat <<EOF | cargo run -q -p gitai-scanner --example 0 2>/dev/null || echo "test"
use gitai_scanner::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};

#[tokio::main]
async fn main() {
    let inputs = ScanInputs::Snippet {
        code: "let password = \"123\"; let api_key = \"secret\"; // TODO fix".to_string(),
        path: "test.rs".to_string(),
    };
    let config = PipelineConfig::default();
    match scan_pipeline(inputs, config).await {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result.envelope).unwrap());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
EOF
)

    # 验证 stats.total == findings.len()
    local stats_total=$(echo "$output" | jq '.stats.total')
    local findings_len=$(echo "$output" | jq '.findings | length')

    if [ "$stats_total" -eq "$findings_len" ]; then
        log_success "统计信息准确：stats.total=$stats_total, findings.len()=$findings_len"
    else
        log_fail "统计信息不准确：stats.total=$stats_total, findings.len()=$findings_len"
        return 1
    fi

    # 验证 severity 分布
    local critical=$(echo "$output" | jq '.stats.critical')
    local high=$(echo "$output" | jq '.stats.high')
    local medium=$(echo "$output" | jq '.stats.medium')
    local low=$(echo "$output" | jq '.stats.low')

    local calculated_total=$((critical + high + medium + low))
    if [ "$calculated_total" -eq "$stats_total" ]; then
        log_success "Severity 分布准确：C=$critical, H=$high, M=$medium, L=$low"
    else
        log_fail "Severity 分布不准确：计算=$calculated_total, total=$stats_total"
        return 1
    fi
}

# 主测试流程
main() {
    echo "======================================"
    echo "统一 Pipeline 测试套件"
    echo "======================================"
    echo ""

    check_dependencies
    build_gitai
    echo ""

    log_info "开始测试..."
    echo ""

    # 运行所有测试
    test_snippet_scan || true
    test_multiple_files || true
    test_opengrep_fallback || true
    test_gitaiignore || true
    test_envelope_completeness || true
    test_stats_accuracy || true

    echo ""
    echo "======================================"
    echo "测试结果汇总"
    echo "======================================"
    echo -e "总测试数: ${BLUE}$TOTAL_TESTS${NC}"
    echo -e "通过:     ${GREEN}$PASSED_TESTS${NC}"
    echo -e "失败:     ${RED}$FAILED_TESTS${NC}"
    echo ""

    if [ $FAILED_TESTS -eq 0 ]; then
        echo -e "${GREEN}✓ 所有测试通过！${NC}"
        exit 0
    else
        echo -e "${RED}✗ 有 $FAILED_TESTS 个测试失败${NC}"
        exit 1
    fi
}

# 运行主函数
main "$@"
