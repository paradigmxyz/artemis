# 🚀 如何推送代码到 GitHub

## ⚠️ 重要：这些命令必须在你的终端运行，不是告诉 AI

---

## 📍 第1步：打开终端

在 Claude Code 界面中，找到终端窗口（通常在底部）

---

## 📍 第2步：确认你在正确的位置

在终端输入：

```bash
pwd
```

应该显示：`/home/user/artemis`

如果不是，输入：
```bash
cd /home/user/artemis
```

---

## 📍 第3步：确认分支

```bash
git branch
```

应该看到 `*` 在 `claude/review-sota-gap-plan-011CUpGcNSSfXwruBsNpiC56` 前面

---

## 📍 第4步：查看要推送的 commits

```bash
git log --oneline -5
```

应该看到：
```
168c781 docs: Add comprehensive improvements summary
513b090 feat: Add enhanced mempool collector and multi-builder executor
2c901d9 feat: Add advanced gas optimization framework
81ad07c docs: Add comprehensive SOTA gap analysis and improvement plan
```

---

## 📍 第5步：推送到 GitHub

复制并粘贴这个命令到你的终端：

```bash
git push -u origin claude/review-sota-gap-plan-011CUpGcNSSfXwruBsNpiC56
```

按回车。

---

## 📍 第6步：输入认证信息

会提示：

```
Username for 'https://github.com':
```
输入：`matic0209`

然后提示：
```
Password for 'https://matic0209@github.com':
```
输入：**你的 GitHub Personal Access Token**（不是密码！）

**注意**：输入时不会显示任何字符，这是正常的。直接粘贴 token，然后按回车。

---

## 📍 第7步：等待推送完成

应该看到类似：
```
Enumerating objects: XX, done.
Counting objects: 100% (XX/XX), done.
...
To https://github.com/matic0209/artemis.git
 * [new branch]      claude/review-sota-gap-plan-011CUpGcNSSfXwruBsNpiC56 -> claude/review-sota-gap-plan-011CUpGcNSSfXwruBsNpiC56
```

---

## ✅ 成功！

推送完成后，那个烦人的提示就会消失。

---

## 🆘 如果没有 Token

1. 访问：https://github.com/settings/tokens
2. 点击 "Generate new token (classic)"
3. 给 token 起个名字（如 "Artemis Dev"）
4. 勾选 `repo` 权限
5. 点击底部 "Generate token"
6. **立即复制 token**（只显示一次！）
7. 保存在安全的地方

---

## ❌ 常见错误

### 错误：403 Permission denied
- 原因：Token 错误或没有输入
- 解决：使用正确的 token

### 错误：fatal: Authentication failed
- 原因：用户名或 token 错误
- 解决：确认用户名是 `matic0209`，token 是最新的

### 错误：repository not found
- 原因：仓库名或地址错误
- 解决：确认命令完全正确

---

## 🤔 还是不行？

把完整的错误信息发给 AI，包括：
- 你运行的命令
- 所有输出

AI 会帮你诊断！

---

**现在去试试吧！** 🚀
