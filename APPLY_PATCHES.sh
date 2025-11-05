#!/bin/bash
# 应用 Git Patch 文件的脚本
# 在 Claude Code 终端中运行此脚本

set -e  # 遇到错误时退出

echo "=========================================="
echo "Artemis SOTA Improvements - Patch 应用脚本"
echo "=========================================="
echo ""

# 检查是否在正确的目录
if [ ! -d ".git" ]; then
    echo "❌ 错误: 当前目录不是 git 仓库"
    echo "请先 cd 到 artemis 目录"
    exit 1
fi

# 检查远程仓库
REMOTE_URL=$(git config --get remote.origin.url)
echo "当前仓库: $REMOTE_URL"
echo ""

# 创建新分支
BRANCH_NAME="claude/review-sota-gap-plan-011CUpGcNSSfXwruBsNpiC56"
echo "创建新分支: $BRANCH_NAME"
git checkout -b $BRANCH_NAME 2>/dev/null || git checkout $BRANCH_NAME

echo ""
echo "=========================================="
echo "准备应用 7 个 patch 文件..."
echo "=========================================="
echo ""

# Patch 文件列表
PATCHES=(
    "0001-docs-Add-comprehensive-SOTA-gap-analysis-and-improve.patch"
    "0002-feat-Add-advanced-gas-optimization-framework.patch"
    "0003-feat-Add-enhanced-mempool-collector-and-multi-builde.patch"
    "0004-docs-Add-comprehensive-improvements-summary.patch"
    "0005-docs-Add-step-by-step-push-guide-for-users.patch"
    "0006-docs-Add-comprehensive-git-authentication-research-r.patch"
    "0007-docs-Add-guide-for-syncing-code-from-Claude-Web-to-C.patch"
)

# 检查 patch 文件位置
PATCH_DIR=""
if [ -d "./patches" ]; then
    PATCH_DIR="./patches"
elif [ -d "/tmp/patches" ]; then
    PATCH_DIR="/tmp/patches"
else
    echo "❌ 错误: 找不到 patch 文件目录"
    echo ""
    echo "请将 patch 文件放在以下位置之一:"
    echo "  - ./patches/"
    echo "  - /tmp/patches/"
    echo ""
    echo "或者手动指定目录:"
    echo "  export PATCH_DIR=/path/to/patches"
    echo "  bash APPLY_PATCHES.sh"
    exit 1
fi

echo "找到 patch 目录: $PATCH_DIR"
echo ""

# 应用每个 patch
for PATCH in "${PATCHES[@]}"; do
    PATCH_FILE="$PATCH_DIR/$PATCH"

    if [ ! -f "$PATCH_FILE" ]; then
        echo "⚠️  警告: 找不到 $PATCH"
        continue
    fi

    echo "📦 应用: $PATCH"

    if git am "$PATCH_FILE"; then
        echo "✅ 成功"
    else
        echo "❌ 失败"
        echo ""
        echo "如果遇到冲突，请运行:"
        echo "  git am --abort     # 取消应用"
        echo "  git am --skip      # 跳过当前 patch"
        echo "  git am --continue  # 解决冲突后继续"
        exit 1
    fi

    echo ""
done

echo "=========================================="
echo "✅ 所有 patch 应用成功!"
echo "=========================================="
echo ""

# 显示结果
echo "查看提交历史:"
git log --oneline -7
echo ""

echo "=========================================="
echo "下一步: 推送到 GitHub"
echo "=========================================="
echo ""
echo "运行以下命令:"
echo "  git push -u origin $BRANCH_NAME"
echo ""
echo "然后输入你的 GitHub 认证信息:"
echo "  Username: matic0209"
echo "  Password: <你的 GitHub Personal Access Token>"
echo ""
