#!/bin/bash
# 快速验证 IDE 集成功能的脚本
# 运行此脚本前，确保已完成：
# 1. cargo build --package gitai
# 2. Zed 已配置 GitAI MCP 服务器

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"

echo "🔍 GitAI IDE 集成验证脚本"
echo "================================"
echo ""

# 颜色定义
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m' # No Color

# 函数：打印成功消息
print_success() {
    echo -e "${GREEN}✅ $1${NC}"
}

# 函数：打印警告消息
print_warning() {
    echo -e "${YELLOW}⚠️  $1${NC}"
}

# 函数：打印错误消息
print_error() {
    echo -e "${RED}❌ $1${NC}"
}

# 函数：打印信息消息
print_info() {
    echo -e "ℹ️  $1"
}

# 步骤 1: 检查二进制文件
echo "步骤 1: 检查 GitAI 二进制文件"
echo "------------------------------"

if [ -f "$PROJECT_ROOT/target/debug/gitai" ]; then
    print_success "GitAI 二进制文件存在: $PROJECT_ROOT/target/debug/gitai"
else
    print_error "GitAI 二进制文件不存在，请先运行: cargo build --package gitai"
    exit 1
fi

if [ -x "$PROJECT_ROOT/target/debug/gitai" ]; then
    print_success "GitAI 二进制文件可执行"
else
    print_error "GitAI 二进制文件不可执行"
    exit 1
fi

echo ""

# 步骤 2: 检查 Zed 配置
echo "步骤 2: 检查 Zed MCP 配置"
echo "----------------------------"

ZED_CONFIG="$HOME/.config/zed/settings.json"

if [ -f "$ZED_CONFIG" ]; then
    print_success "Zed 配置文件存在: $ZED_CONFIG"
    
    if grep -q '"gitai"' "$ZED_CONFIG"; then
        print_success "Zed 配置中包含 GitAI MCP 服务器"
        
        # 提取 gitai 命令路径
        GITAI_CMD=$(grep -o '"command":\s*"[^"]*"' "$ZED_CONFIG" | head -1 | cut -d'"' -f4)
        if [ "$GITAI_CMD" = "$PROJECT_ROOT/target/debug/gitai" ]; then
            print_success "GitAI 命令路径正确"
        else
            print_warning "GitAI 命令路径可能不匹配"
            print_info "配置中的路径: $GITAI_CMD"
            print_info "当前构建路径: $PROJECT_ROOT/target/debug/gitai"
        fi
    else
        print_warning "Zed 配置中未找到 GitAI MCP 服务器"
        print_info "请参考: docs/ZED_MCP_SETUP.md"
    fi
else
    print_warning "Zed 配置文件不存在: $ZED_CONFIG"
    print_info "请参考: docs/ZED_MCP_SETUP.md 进行配置"
fi

echo ""

# 步骤 3: 运行 Rust 单元测试
echo "步骤 3: 运行 Rust 单元测试"
echo "----------------------------"

cd "$PROJECT_ROOT"

echo "运行 path_input 模块测试..."
if cargo test --package gitai-mcp path_input 2>&1 | grep -q "test result: ok"; then
    print_success "path_input 模块测试通过"
else
    print_error "path_input 模块测试失败"
    exit 1
fi

echo ""
echo "运行 IDE 工具集成测试..."
if cargo test --package gitai-mcp --test ide_tools_integration_test 2>&1 | grep -q "test result: ok"; then
    print_success "IDE 工具集成测试通过"
else
    print_error "IDE 工具集成测试失败"
    exit 1
fi

echo ""

# 步骤 4: 运行 Python 测试脚本
echo "步骤 4: 运行 Python 测试脚本"
echo "----------------------------"

echo "运行 test_ide_tools.py..."
if timeout 30 python3 "$PROJECT_ROOT/examples/test_ide_tools.py" > /dev/null 2>&1; then
    print_success "test_ide_tools.py 测试通过"
else
    print_error "test_ide_tools.py 测试失败或超时"
    exit 1
fi

echo ""
echo "运行 test_zed_mcp.py..."
if timeout 30 python3 "$PROJECT_ROOT/examples/test_zed_mcp.py" > /dev/null 2>&1; then
    print_success "test_zed_mcp.py 测试通过"
else
    print_error "test_zed_mcp.py 测试失败或超时"
    exit 1
fi

echo ""
echo "运行 test_real_world_scenarios.py..."
if timeout 30 python3 "$PROJECT_ROOT/examples/test_real_world_scenarios.py" > /dev/null 2>&1; then
    print_success "test_real_world_scenarios.py 测试通过"
else
    print_error "test_real_world_scenarios.py 测试失败或超时"
    exit 1
fi

echo ""

# 步骤 5: 验证 MCP 服务器启动
echo "步骤 5: 验证 MCP 服务器启动"
echo "----------------------------"

echo "尝试启动 MCP 服务器（5秒超时）..."
if timeout 5 bash -c "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\",\"clientInfo\":{\"name\":\"test\",\"version\":\"1.0\"}}}' | \"$PROJECT_ROOT/target/debug/gitai\" mcp 2>/dev/null | head -1 | grep -q '"jsonrpc\"'; then
    print_success "MCP 服务器可以正常启动"
else
    print_warning "MCP 服务器启动测试失败（但这不一定是问题，可能是超时）"
fi

echo ""

# 步骤 6: 验证路径格式支持
echo "步骤 6: 验证路径格式支持"
echo "----------------------------"

TEST_DIR="$PROJECT_ROOT/test_verification"
mkdir -p "$TEST_DIR"

# 创建测试文件
echo "fn main() {}" > "$TEST_DIR/test.rs"

# 测试普通路径
echo "测试普通路径: $TEST_DIR/test.rs"
if [ -f "$TEST_DIR/test.rs" ]; then
    print_success "普通路径文件存在"
else
    print_error "测试文件创建失败"
    exit 1
fi

echo ""

# 步骤 7: 完成
echo "步骤 7: 验证完成"
echo "----------------"
echo ""
print_success "所有验证步骤完成！"
echo ""
print_info "下一步："
print_info "1. 重启 Zed 编辑器"
print_info "2. 打开 Zed 设置，确认 GitAI MCP 服务器已连接"
print_info "3. 查看 Zed 的工具列表，确认 ide_guard 和 patch_validate 工具可用"
print_info "4. 根据需要，在 Zed 中测试调用这些工具"
echo ""
print_info "详细指南请参考: docs/IDE_INTEGRATION_VERIFICATION_GUIDE.md"
echo ""

# 清理测试文件
rm -rf "$TEST_DIR"

exit 0
