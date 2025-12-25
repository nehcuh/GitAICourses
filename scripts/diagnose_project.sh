#!/bin/bash
# GitAI 项目诊断脚本
# 用于分析项目结构、依赖关系、代码质量等

set -e

echo "========================================="
echo "GitAI 项目诊断报告"
echo "========================================="
echo ""
date +"开始时间: %Y-%m-%d %H:%M:%S"
echo ""

# ============================================
# 1. 项目结构分析
# ============================================
echo "========================================="
echo "1. 项目结构分析"
echo "========================================="

# 计算每个模块的代码行数
echo ""
echo "各模块代码行数 (LoC):"
echo "----------------------------------------"

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate" ]; then
        # 计算总行数
        total_lines=$(find "$crate/src" -name "*.rs" -type f -exec cat {} \; | wc -l)
        
        # 计算文件数量
        file_count=$(find "$crate/src" -name "*.rs" -type f | wc -l)
        
        # 计算最长的文件
        longest_file=$(find "$crate/src" -name "*.rs" -type f -exec wc -l {} + {} \; | sort -rn | head -1 | awk '{print $2}')
        
        echo ""
        echo "📦 $crate:"
        echo "  - 代码行数: $total_lines"
        echo "  - 文件数量: $file_count"
        echo "  - 平均行数/文件: $((total_lines / file_count))"
        echo "  - 最长文件: $(basename $longest_file)"
    fi
done

# ============================================
# 2. 依赖关系分析
# ============================================
echo ""
echo "========================================="
echo "2. 依赖关系分析"
echo "========================================="

echo ""
echo "各模块的外部依赖数量:"
echo "----------------------------------------"

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -f "$crate/Cargo.toml" ]; then
        # 统计外部依赖（不包括 workspace 内部的）
        dep_count=$(grep -E '^(\w+)|^(\w+)\s*=' "$crate/Cargo.toml" | wc -l)
        
        # 获取最依赖的外部 crate
        top_dep=$(grep -hE '^\w+\s*=' "$crate/Cargo.toml" | sed 's/.*=//' | sort | uniq -c | sort -rn | head -1 | awk '{print $2}')
        
        echo ""
        echo "📦 $crate:"
        echo "  - 外部依赖数: $dep_count"
        echo "  - 最常用依赖: $top_dep"
    fi
done

# 检查循环依赖
echo ""
echo "检查潜在的循环依赖..."
echo "----------------------------------------"

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -f "$crate/Cargo.toml" ]; then
        # 查找对其他 gitai- 模块的依赖
        internal_deps=$(grep -hE 'gitai-(core|scanner|web|cli|mcp|github|devtools)\s*=' "$crate/Cargo.toml" | sed 's/.*=//' | sort -u)
        
        if [ ! -z "$internal_deps" ]; then
            echo "📦 $crate 依赖:"
            for dep in $internal_deps; do
                echo "  - $dep"
                
                # 检查反向依赖
                if [ -f "$dep/Cargo.toml" ]; then
                    rev_dep=$(grep -h "gitai-$crate\|path.*\"$crate\"" "$dep/Cargo.toml" || true)
                    if [ -n "$rev_dep" ]; then
                        echo "    ⚠️  潜在循环: $crate -> $dep -> $crate"
                    fi
                fi
            done
        fi
    fi
done

# ============================================
# 3. 代码质量分析
# ============================================
echo ""
echo "========================================="
echo "3. 代码质量分析"
echo "========================================="

echo ""
echo "使用 clippy 检查代码质量..."
echo "----------------------------------------"

# 对每个模块运行 clippy
for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate" ]; then
        echo ""
        echo "📦 $crate:"
        
        # 运行 clippy 并统计警告数量
        clippy_output=$(cargo clippy -p "$crate" -- -W clippy::all 2>&1 || true)
        
        if [ -n "$clippy_output" ]; then
            # 统计警告数量
            warning_count=$(echo "$clippy_output" | grep -c "warning:" || echo "0")
            error_count=$(echo "$clippy_output" | grep -c "error:" || echo "0")
            
            echo "  - 警告数: $warning_count"
            echo "  - 错误数: $error_count"
            
            # 检查常见的 clippy 警告
            if echo "$clippy_output" | grep -q "unused_imports"; then
                echo "  - ⚠️  发现未使用的导入"
            fi
            if echo "$clippy_output" | grep -q "panic"; then
                echo "  - ⚠️  可能存在 panic"
            fi
        else
            echo "  - ✅ 没有警告和错误"
        fi
    fi
done

# ============================================
# 4. 测试覆盖率分析
# ============================================
echo ""
echo "========================================="
echo "4. 测试覆盖率分析"
echo "========================================="

echo ""
echo "统计测试代码行数..."
echo "----------------------------------------"

total_test_lines=0
total_src_lines=0

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate" ]; then
        # 统计测试代码行数
        test_lines=$(find "$crate/tests" -name "*.rs" -type f -exec cat {} \; 2>/dev/null | wc -l || echo "0")
        src_lines=$(find "$crate/src" -name "*.rs" -type f -exec cat {} \; 2>/dev/null | wc -l || echo "0")
        
        total_test_lines=$((total_test_lines + test_lines))
        total_src_lines=$((total_src_lines + src_lines))
        
        # 计算测试覆盖率（粗略估计）
        if [ $src_lines -gt 0 ]; then
            coverage=$((test_lines * 100 / src_lines))
            echo ""
            echo "📦 $crate:"
            echo "  - 测试代码行数: $test_lines"
            echo "  - 源代码行数: $src_lines"
            echo "  - 测试覆盖率: $coverage%"
        fi
    fi
done

echo ""
echo "总计:"
echo "  - 总测试代码行数: $total_test_lines"
echo "  - 总源代码行数: $total_src_lines"
echo "  - 总测试覆盖率: $((total_test_lines * 100 / total_src_lines))%"

# ============================================
# 5. 安全检查
# ============================================
echo ""
echo "========================================="
echo "5. 安全检查"
echo "========================================="

echo ""
echo "扫描硬编码的敏感信息..."
echo "----------------------------------------"

# 检查常见的安全问题
sensitive_patterns=(
    "password\s*="
    "secret\s*="
    "api_key\s*="
    "token\s*="
    "AKIA"  # AWS Access Key
    "sk_live_"  # Stripe Live Key
)

sensitive_files=0
sensitive_matches=0

for pattern in "${sensitive_patterns[@]}"; do
    matches=$(grep -rn "$pattern" --include="*.rs" --include="*.py" --exclude-dir=target . 2>/dev/null || true)
    if [ -n "$matches" ]; then
        sensitive_files=$(echo "$matches" | wc -l)
        sensitive_matches=$((sensitive_matches + sensitive_files))
        echo "  ⚠️  发现模式 \"$pattern\" ($sensitive_files 个匹配)"
    fi
done

echo ""
echo "安全检查总结:"
echo "  - 敏感文件数: $sensitive_files"
echo "  - 总匹配数: $sensitive_matches"
echo "  - 严重程度: $([ $sensitive_files -gt 0 ] && echo "High" || echo "Low")"

# ============================================
# 6. 复杂度分析
# ============================================
echo ""
echo "========================================="
echo "6. 代码复杂度分析"
echo "----------------------------------------"

echo ""
echo "计算圈复杂度 (Cyclomatic Complexity)..."
echo "----------------------------------------"

# 简单估算：统计函数和控制流语句
for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate/src" ]; then
        # 统计函数数量
        function_count=$(grep -rhE '^\s*(pub\s+)?(async\s+)?fn\s+\w+' "$crate/src" --include="*.rs" | wc -l)
        
        # 统计控制流语句
        control_flow=$(grep -rhE '\s(if|else|match|while|for|loop)\s*\(' "$crate/src" --include="*.rs" | wc -l)
        
        # 估算复杂度 (每个函数基础分 1，每个控制流 +1)
        if [ $function_count -gt 0 ]; then
            complexity=$(((function_count + control_flow) * 100) / function_count))
        else
            complexity=0
        fi
        
        echo ""
        echo "📦 $crate:"
        echo "  - 函数数量: $function_count"
        echo "  - 控制流语句: $control_flow"
        echo "  - 估算复杂度: $complexity"
        
        # 根据复杂度评级
        if [ $complexity -lt 100 ]; then
            echo "  - 复杂度评级: Low"
        elif [ $complexity -lt 200 ]; then
            echo "  - 复杂度评级: Medium"
        elif [ $complexity -lt 400 ]; then
            echo "  - 复杂度评级: High"
        else
            echo "  - 复杂度评级: Very High ⚠️"
        fi
    fi
done

# ============================================
# 7. 架构边界分析
# ============================================
echo ""
echo "========================================="
echo "7. 架构边界分析"
echo "----------------------------------------"

echo ""
echo "分析模块间的耦合度..."
echo "----------------------------------------"

# 统计 pub use 语句（跨模块的内部使用）
cross_module_uses=0

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate/src" ]; then
        # 统计 pub use 语句
        pub_uses=$(grep -rh "pub use.*gitai-" "$crate/src" --include="*.rs" | wc -l)
        
        if [ $pub_uses -gt 0 ]; then
            echo ""
            echo "📦 $crate:"
            echo "  - 跨模块 pub use 数: $pub_uses"
            
            # 列出跨模块引用
            echo "  - 跨模块引用:"
            grep -h "pub use.*gitai-" "$crate/src" --include="*.rs" | sed 's/.*use //' | sed 's/::.*//' | sort -u | while read line; do
                echo "    - $line"
            done
            cross_module_uses=$((cross_module_uses + pub_uses))
        fi
    fi
done

echo ""
echo "跨模块依赖总结:"
echo "  - 总跨模块 pub use 数: $cross_module_uses"
echo "  - 耦合度评估: $([ $cross_module_uses -lt 10 ] && echo "Low" || [ $cross_module_uses -lt 30 ] && echo "Medium" || echo "High")"

# ============================================
# 8. 文档完整性检查
# ============================================
echo ""
echo "========================================="
echo "8. 文档完整性检查"
echo "========================================="

echo ""
echo "检查文档完整性..."
echo "----------------------------------------"

# 统计公共 API 的文档覆盖率
total_apis=0
documented_apis=0

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate/src" ]; then
        # 统计 pub fn/pub struct/pub enum/pub mod
        pub_items=$(grep -rhE '^\s*(pub\s+) (fn|struct|enum|mod)' "$crate/src" --include="*.rs" | wc -l)
        
        # 统计有文档注释的 pub 项
        documented_items=$(grep -B 2 -rhE '///' "$crate/src" --include="*.rs" | grep -A 1 -rhE '^\s*(pub\s+)(fn|struct|enum)' | wc -l)
        
        total_apis=$((total_apis + pub_items))
        documented_apis=$((documented_apis + documented_items))
        
        if [ $pub_items -gt 0 ]; then
            coverage=$((documented_items * 100 / pub_items))
            echo ""
            echo "📦 $crate:"
            echo "  - 公共 API 数: $pub_items"
            echo "  - 已文档 API 数: $documented_items"
            echo "  - 文档覆盖率: $coverage%"
        fi
    fi
done

echo ""
echo "文档完整性总结:"
echo "  - 总公共 API 数: $total_apis"
echo "  - 已文档 API 数: $documented_apis"
echo "  - 整体文档覆盖率: $((documented_apis * 100 / total_apis))%"

# ============================================
# 9. 性能热点分析
# ============================================
echo ""
echo "========================================="
echo "9. 性能热点分析"
echo "----------------------------------------"

echo ""
echo "查找可能的性能热点..."
echo "----------------------------------------"

# 查找嵌套循环（性能热点）
nested_loops=$(grep -rn 'for.*{' . --include="*.rs" | grep -v '//' | wc -l)

# 查找 clone() 调用（可能导致堆分配）
clone_calls=$(grep -rn '\.clone()' . --include="*.rs" | grep -v '//' | wc -l)

# 查找 unwrap() 调用（可能导致 panic）
unwrap_calls=$(grep -rn '\.unwrap()' . --include="*.rs" | grep -v '//' | wc -l)

# 查找 String::from() 调用（可能导致字符串分配）
string_from_calls=$(grep -rn 'String::from' . --include="*.rs" | grep -v '//' | wc -l)

echo "性能热点统计:"
echo "  - 嵌套循环数: $nested_loops"
echo "  - clone() 调用数: $clone_calls"
echo "  - unwrap() 调用数: $unwrap_calls"
echo "  - String::from() 调用数: $string_from_calls"

if [ $nested_loops -gt 50 ] || [ $clone_calls -gt 100 ] || [ $unwrap_calls -gt 50 ]; then
    echo "  - ⚠️  建议进行性能优化"
else
    echo "  - ✅ 代码质量良好"
fi

# ============================================
# 10. 生成诊断报告
# ============================================
echo ""
echo "========================================="
echo "10. 生成诊断报告"
echo "========================================="

echo ""
echo "📊 诊断总结"
echo "========================================"

# 汇总问题
total_lo_files=0
total_high_complexity=0

for crate in gitai-core gitai-scanner gitai-web gitai-cli gitai-mcp gitai-github gitai-devtools; do
    if [ -d "$crate/src" ]; then
        # 检查是否有过长的文件（>500 行）
        large_files=$(find "$crate/src" -name "*.rs" -exec awk 'NR>500 {print FILENAME}' {} \; | wc -l)
        total_lo_files=$((total_lo_files + large_files))
    fi
done

echo ""
echo "问题汇总:"
echo "----------------------------------------"
echo "  - 总测试代码行数: $total_test_lines"
echo "  - 总源代码行数: $total_src_lines"
echo "  - 测试覆盖率: $((total_test_lines * 100 / total_src_lines))%"
echo "  - 敏感匹配数: $sensitive_matches"
echo "  - 跨模块依赖: $cross_module_uses"
echo "  - 文档覆盖率: $((documented_apis * 100 / total_apis))%"

echo ""
echo "改进建议 (按优先级):"
echo "----------------------------------------"

if [ $sensitive_matches -gt 0 ]; then
    echo "P0 - 立即处理安全问题:"
    echo "  1. 移除或替换所有硬编码的敏感信息"
    echo "  2. 使用环境变量配置敏感数据"
fi

if [ $((total_test_lines * 100 / total_src_lines)) -lt 50 ]; then
    echo "P0 - 提高测试覆盖率:"
    echo "  1. 为公共 API 添加单元测试"
    echo "  2. 添加集成测试覆盖核心功能"
fi

if [ $cross_module_uses -gt 30 ]; then
    echo "P1 - 降低模块耦合度:"
    echo "  1. 重构模块边界，减少跨模块依赖"
    echo "  2. 使用依赖注入或消息传递"
fi

if [ $((documented_apis * 100 / total_apis)) -lt 60 ]; then
    echo "P1 - 完善文档:"
    echo "  1. 为所有公共 API 添加文档注释"
    echo "  2. 使用 rustdoc 生成 API 文档"
fi

if [ $nested_loops -gt 50 ]; then
    echo "P2 - 优化性能:"
    echo "  1. 减少嵌套循环，使用迭代器"
    echo "  2. 避免不必要的 clone()，使用引用"
    echo "  3. 使用 unwrap_or() 替代 unwrap()"
fi

if [ $total_lo_files -gt 10 ]; then
    echo "P2 - 简化复杂模块:"
    echo "  1. 拆分过长的文件（>500 行）"
    echo "  2. 使用单一职责原则"
    echo "  3. 提取通用逻辑到独立函数"
fi

echo ""
date +"结束时间: %Y-%m-%d %H:%M:%S"
echo ""
echo "========================================="
echo "诊断完成！"
echo "========================================="
