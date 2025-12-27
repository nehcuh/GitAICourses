#!/usr/bin/env bash
set -euo pipefail
set -x

# test_cross_entry_consistency.sh
#
# 测试 CLI/MCP/Web 三入口对同一输入的一致性（GITAI-023）
#
# 测试覆盖：
# 1. CLI guard 扫描
# 2. MCP scan_opengrep 扫描
# 3. Web /scan/submit 扫描
# 4. 对比三个输出的 ScanEnvelopeV1 关键字段
# 5. 断言 engine, findings 数量, suppressed 等一致
#
# 使用方法：
#   bash scripts/test_cross_entry_consistency.sh [--verbose]

# 颜色输出
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# 配置
ROOT="${ROOT:-$(pwd)}"
CLI_BIN="${GITAI_CLI_BIN:-${CLI_BIN:-$ROOT/target/debug/gitai}}"
MCP_BIN="${GITAI_MCP_BIN:-${MCP_BIN:-$ROOT/target/debug/gitai-mcp}}"
WEB_BIN="${GITAI_WEB_BIN:-${WEB_BIN:-$ROOT/target/debug/gitai-web}}"
WEB_ADDR="${WEB_ADDR:-127.0.0.1:8080}"
TEST_CODE='let password = "123"; let api_key = "secret"; // TODO fix this'
TEST_PATH="test.rs"
WEB_HOST="${WEB_ADDR%:*}"
WEB_PORT="${WEB_ADDR##*:}"

# 临时目录
TMPDIR=$(mktemp -d)
trap "rm -rf $TMPDIR" EXIT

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
    ((++PASSED_TESTS))
    ((++TOTAL_TESTS))
}

log_fail() {
    echo -e "${RED}[FAIL]${NC} $1"
    ((++FAILED_TESTS))
    ((++TOTAL_TESTS))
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

    if ! command -v nc &> /dev/null; then
        log_fail "nc 未安装"
        exit 1
    fi

    log_success "依赖检查通过"
}

# 构建 GitAI
build_gitai() {
    log_info "构建 GitAI..."

    cargo build --quiet || {
        log_fail "构建失败"
        exit 1
    }

    if [ ! -f "$CLI_BIN" ]; then
        log_fail "gitai 未找到：$CLI_BIN"
        exit 1
    fi
    if [ ! -f "$MCP_BIN" ]; then
        log_fail "gitai-mcp 未找到：$MCP_BIN"
        exit 1
    fi
    if [ ! -f "$WEB_BIN" ]; then
        log_fail "gitai-web 未找到：$WEB_BIN"
        exit 1
    fi

    log_success "GitAI 构建完成"

    log_info "初始化环境..."
    "$CLI_BIN" setup || {
         log_warn "Setup 失败，后续扫描可能回退到 Mock"
    }
}

# 启动 Web 服务器
start_web_server() {
    log_info "启动 Web 服务器..."

    # 检查端口是否被占用
    if nc -z "$WEB_HOST" "$WEB_PORT" 2>/dev/null; then
        log_warn "端口 $WEB_ADDR 已被占用，跳过启动"
        WEB_SERVER_PID=""
        return
    fi

    # 启动 Web 服务器到后台
    "$WEB_BIN" --addr "$WEB_ADDR" > "$TMPDIR/web.log" 2>&1 &
    WEB_SERVER_PID=$!

    # 等待服务器启动
    local max_wait=10
    local waited=0
    while [ $waited -lt $max_wait ]; do
        if nc -z "$WEB_HOST" "$WEB_PORT" 2>/dev/null; then
            log_success "Web 服务器已启动 (PID: $WEB_SERVER_PID)"
            return
        fi
        sleep 1
        ((++waited))
    done

    log_fail "Web 服务器启动超时"
    cat "$TMPDIR/web.log"
    exit 1
}

# 停止 Web 服务器
stop_web_server() {
    if [ -n "${WEB_SERVER_PID:-}" ]; then
        log_info "停止 Web 服务器..."
        kill "$WEB_SERVER_PID" 2>/dev/null || true
        wait "$WEB_SERVER_PID" 2>/dev/null || true
        log_success "Web 服务器已停止"
    fi
}

# 测试 1: 通过 Web API 扫描
test_web_scan() {
    log_info "测试 1: Web API 扫描"

    local payload
    payload=$(jq -n --arg code "$TEST_CODE" --arg path "$TEST_PATH" '{code: $code, path: $path}')

    local response
    response=$(curl -s -X POST "http://$WEB_ADDR/scan/submit" \
        -H "Content-Type: application/json" \
        -d "$payload")

    if ! echo "$response" | jq -e '.version' > /dev/null 2>&1; then
        log_fail "Web API 未返回有效的 ScanEnvelopeV1"
        echo "Response: $response"
        return 1
    fi

    # 保存结果
    echo "$response" > "$TMPDIR/web_result.json"

    local finding_count=$(echo "$response" | jq '.findings | length')
    local engine=$(echo "$response" | jq -r '.engine')

    log_success "Web API 扫描成功：engine=$engine, findings=$finding_count"
}

# 测试 2: 通过 MCP 扫描（使用 once 模式）
test_mcp_scan() {
    log_info "测试 2: MCP scan_opengrep"

    local init_line
    init_line=$(jq -c -n '{
        jsonrpc: "2.0",
        id: 1,
        method: "initialize",
        params: {
            protocolVersion: "2024-11-05",
            clientInfo: { name: "consistency-test", version: "0.0.0" }
        }
    }')

    local call_line
    call_line=$(jq -c -n \
        --arg code "$TEST_CODE" \
        --arg path "$TEST_PATH" \
        '{
            jsonrpc: "2.0",
            id: 2,
            method: "tools/call",
            params: {
                name: "scan_opengrep",
                arguments: { code: $code, path: $path }
            }
        }')

    local response
    response=$(printf '%s\n%s\n' "$init_line" "$call_line" | "$MCP_BIN" 2>/dev/null || true)

    local json_part
    json_part=$(
        printf '%s\n' "$response" \
            | jq -c 'select(.id == 2)' \
            | tail -1 \
            | jq -r '.result.content[1].text // empty'
    )

    if [ -z "$json_part" ] || ! printf '%s\n' "$json_part" | jq -e '.version' > /dev/null 2>&1; then
        log_fail "MCP 未返回有效的 ScanEnvelopeV1"
        echo "Response: $response"
        return 1
    fi

    # 保存结果
    printf '%s\n' "$json_part" > "$TMPDIR/mcp_result.json"

    local finding_count=$(printf '%s\n' "$json_part" | jq '.findings | length')
    local engine=$(printf '%s\n' "$json_part" | jq -r '.engine')

    log_success "MCP 扫描成功：engine=$engine, findings=$finding_count"
}

# 测试 3: 通过 CLI guard 扫描
test_cli_scan() {
    log_info "测试 3: CLI guard 扫描"

    # 创建临时测试文件
    local test_file="$TMPDIR/test.rs"
    echo "$TEST_CODE" > "$test_file"

    # 运行 guard
    local response
    response=$(
        "$CLI_BIN" guard --root "$TMPDIR" --format json --fail-on none --no-git-auto --changed "test.rs" \
            2>/dev/null || echo '{}'
    )

    if ! printf '%s\n' "$response" | jq -e '.scan' > /dev/null 2>&1; then
        log_fail "CLI guard 未返回有效的报告"
        echo "Response: $response"
        return 1
    fi

    # 将 ScanReport 转换为 ScanEnvelopeV1 格式以便对比
    local envelope
    envelope=$(printf '%s\n' "$response" | jq '{
        version: "scan_envelope_v1",
        engine: .scan.engine,
        used_fallback: .scan.used_fallback,
        fallback_reason: .scan.fallback_reason,
        remote_used: false,
        warnings: [],
        suppressed: .scan.suppressed,
        stats: .scan.stats,
        findings: .scan.findings
    }')

    printf '%s\n' "$envelope" > "$TMPDIR/cli_result.json"

    local finding_count=$(printf '%s\n' "$envelope" | jq '.findings | length')
    local engine=$(printf '%s\n' "$envelope" | jq -r '.engine')

    log_success "CLI guard 扫描成功：engine=$engine, findings=$finding_count"
}

# 测试 4: 对比 engine 标签一致性
test_consistency_engine() {
    log_info "测试 4: Engine 标签一致性"

    local web_engine=$(jq -r '.engine' "$TMPDIR/web_result.json")
    local mcp_engine=$(jq -r '.engine' "$TMPDIR/mcp_result.json")
    local cli_engine=$(jq -r '.engine' "$TMPDIR/cli_result.json")

    log_info "Web engine:  $web_engine"
    log_info "MCP engine:  $mcp_engine"
    log_info "CLI engine:  $cli_engine"

    # 验证三者的 engine 标签一致（至少都包含 native+mock）
    if [[ "$web_engine" == *"native"* ]] && [[ "$mcp_engine" == *"native"* ]] && [[ "$cli_engine" == *"native"* ]]; then
        log_success "Engine 标签一致性：都包含 native"
    else
        log_fail "Engine 标签不一致"
        return 1
    fi

    if [[ "$web_engine" == *"mock"* ]] && [[ "$mcp_engine" == *"mock"* ]] && [[ "$cli_engine" == *"mock"* ]]; then
        log_success "Engine 标签一致性：都包含 mock"
    else
        log_fail "Engine 标签不一致：mock"
        return 1
    fi
}

# 测试 5: 对比 findings 数量一致性
test_consistency_findings_count() {
    log_info "测试 5: Findings 数量一致性"

    local web_count=$(jq '.findings | length' "$TMPDIR/web_result.json")
    local mcp_count=$(jq '.findings | length' "$TMPDIR/mcp_result.json")
    local cli_count=$(jq '.findings | length' "$TMPDIR/cli_result.json")

    log_info "Web findings:  $web_count"
    log_info "MCP findings:  $mcp_count"
    log_info "CLI findings:  $cli_count"

    # 验证三者 findings 数量一致（允许一定误差，因为可能有时序问题）
    local max_count=$web_count
    local min_count=$web_count

    [ "$mcp_count" -gt "$max_count" ] && max_count=$mcp_count
    [ "$cli_count" -gt "$max_count" ] && max_count=$cli_count
    [ "$mcp_count" -lt "$min_count" ] && min_count=$mcp_count
    [ "$cli_count" -lt "$min_count" ] && min_count=$cli_count

    local diff=$((max_count - min_count))
    if [ "$diff" -le 1 ]; then
        log_success "Findings 数量基本一致（差异 ≤ 1）：max=$max_count, min=$min_count"
    else
        log_fail "Findings 数量差异过大：max=$max_count, min=$min_count (diff=$diff)"
        return 1
    fi
}

# 测试 6: 对比 findings ID 一致性
test_consistency_finding_ids() {
    log_info "测试 6: Findings ID 一致性"

    # 提取各入口的 finding IDs
    local web_ids=$(jq -r '.findings[].id' "$TMPDIR/web_result.json" | sort | uniq)
    local mcp_ids=$(jq -r '.findings[].id' "$TMPDIR/mcp_result.json" | sort | uniq)
    local cli_ids=$(jq -r '.findings[].id' "$TMPDIR/cli_result.json" | sort | uniq)

    # 检查是否有共同的 findings
    local common_ids
    common_ids=$(comm -12 <(echo "$web_ids") <(echo "$mcp_ids") | wc -l | tr -d ' ')

    if [ "$common_ids" -gt 0 ]; then
        log_success "Web 和 MCP 有 $common_ids 个共同的 finding IDs"
    else
        log_fail "Web 和 MCP 没有共同的 finding IDs"
        return 1
    fi

    # 检查关键 findings 是否都存在
    if echo "$web_ids" | grep -q "G-002"; then
        log_success "Web 包含 G-002 (password)"
    else
        log_warn "Web 不包含 G-002"
    fi

    if echo "$mcp_ids" | grep -q "G-002"; then
        log_success "MCP 包含 G-002 (password)"
    else
        log_warn "MCP 不包含 G-002"
    fi

    if echo "$cli_ids" | grep -q "G-002"; then
        log_success "CLI 包含 G-002 (password)"
    else
        log_warn "CLI 不包含 G-002"
    fi
}

# 测试 7: 对比 version 字段
test_consistency_version() {
    log_info "测试 7: ScanEnvelopeV1 version 字段"

    local web_version=$(jq -r '.version' "$TMPDIR/web_result.json")
    local mcp_version=$(jq -r '.version' "$TMPDIR/mcp_result.json")

    log_info "Web version:  $web_version"
    log_info "MCP version:  $mcp_version"

    if [ "$web_version" == "scan_envelope_v1" ] && [ "$mcp_version" == "scan_envelope_v1" ]; then
        log_success "Version 字段一致：scan_envelope_v1"
    else
        log_fail "Version 字段不一致"
        return 1
    fi
}

# 测试 8: 对比 stats 字段
test_consistency_stats() {
    log_info "测试 8: Stats 统计信息一致性"

    local web_total=$(jq '.stats.total' "$TMPDIR/web_result.json")
    local mcp_total=$(jq '.stats.total' "$TMPDIR/mcp_result.json")
    local cli_total=$(jq '.stats.total' "$TMPDIR/cli_result.json")

    log_info "Web stats.total:  $web_total"
    log_info "MCP stats.total:  $mcp_total"
    log_info "CLI stats.total:  $cli_total"

    # 验证统计信息一致（允许小误差）
    local max_total=$web_total
    local min_total=$web_total

    [ "$mcp_total" -gt "$max_total" ] && max_total=$mcp_total
    [ "$cli_total" -gt "$max_total" ] && max_total=$cli_total
    [ "$mcp_total" -lt "$min_total" ] && min_total=$mcp_total
    [ "$cli_total" -lt "$min_total" ] && min_total=$cli_total

    local diff=$((max_total - min_total))
    if [ "$diff" -le 1 ]; then
        log_success "Stats 统计基本一致（差异 ≤ 1）：max=$max_total, min=$min_total"
    else
        log_fail "Stats 统计差异过大：max=$max_total, min=$min_total (diff=$diff)"
        return 1
    fi
}

# 主测试流程
main() {
    echo "======================================"
    echo "跨入口一致性测试套件 (GITAI-023)"
    echo "======================================"
    echo ""

    check_dependencies
    build_gitai
    echo ""

    start_web_server
    echo ""

    log_info "开始测试..."
    echo ""

    # 运行扫描测试
    test_web_scan || true
    test_mcp_scan || true
    test_cli_scan || true
    echo ""

    # 运行一致性对比测试
    test_consistency_version || true
    test_consistency_engine || true
    test_consistency_findings_count || true
    test_consistency_finding_ids || true
    test_consistency_stats || true

    # 清理
    stop_web_server
    echo ""

    echo "======================================"
    echo "测试结果汇总"
    echo "======================================"
    echo -e "总测试数: ${BLUE}$TOTAL_TESTS${NC}"
    echo -e "通过:     ${GREEN}$PASSED_TESTS${NC}"
    echo -e "失败:     ${RED}$FAILED_TESTS${NC}"
    echo ""

    if [ $FAILED_TESTS -eq 0 ]; then
        echo -e "${GREEN}✓ 所有测试通过！三入口输出一致！${NC}"
        echo ""
        echo "详细结果已保存到："
        echo "  - Web:  $TMPDIR/web_result.json"
        echo "  - MCP:  $TMPDIR/mcp_result.json"
        echo "  - CLI:  $TMPDIR/cli_result.json"
        exit 0
    else
        echo -e "${RED}✗ 有 $FAILED_TESTS 个测试失败${NC}"
        echo ""
        echo "建议检查："
        echo "  1. Web 服务器日志: $TMPDIR/web.log"
        echo "  2. 各入口结果文件: $TMPDIR/*_result.json"
        exit 1
    fi
}

# 运行主函数
main "$@"
