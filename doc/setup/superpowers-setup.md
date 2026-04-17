# Superpowers Skill 接入说明

更新时间：2026-04-16

## 1. 目标

本文档说明如何让本仓库在 Codex 中使用 `obra/superpowers` 提供的 skills。

需要先说明一点：

- `superpowers` 的官方安装方式是 **用户级全局安装**
- 不是把 skill 文件直接放进当前仓库
- 因此“在这个仓库接入”的实际含义是：让你在这个仓库里启动 Codex 时，也能发现并使用这些 skill

## 2. 官方来源

- GitHub 仓库：`https://github.com/obra/superpowers`
- 官方 Codex 安装说明：`https://raw.githubusercontent.com/obra/superpowers/main/.codex/INSTALL.md`

官方给出的 Codex 安装方式是：

1. clone 到 `~/.codex/superpowers`
2. 把 `~/.codex/superpowers/skills` 链接到 `~/.agents/skills/superpowers`
3. 重启 Codex

## 3. 当前机器的实际接入结果

本机已按官方方式完成接入：

- 仓库目录：`/home/harry/.codex/superpowers`
- skills 链接：`/home/harry/.agents/skills/superpowers -> /home/harry/.codex/superpowers/skills`

已确认当前目录下存在有效 skill，例如：

- `brainstorming`
- `using-superpowers`
- `writing-plans`
- `executing-plans`
- `test-driven-development`
- `systematic-debugging`
- `requesting-code-review`

## 4. 官方安装命令

如果后面要在别的机器上复现，按官方文档执行下面这组命令即可：

```bash
git clone "https://github.com/obra/superpowers.git" "$HOME/.codex/superpowers"
mkdir -p "$HOME/.agents/skills"
ln -s "$HOME/.codex/superpowers/skills" "$HOME/.agents/skills/superpowers"
```

然后：

```bash
ls -la "$HOME/.agents/skills/superpowers"
```

最后重启 Codex。

## 5. 更新方式

按官方建议，更新只需要：

```bash
git -C "$HOME/.codex/superpowers" pull --ff-only
```

由于 `skills` 是通过符号链接暴露给 Codex 的，更新后不需要重新复制文件。

## 6. 注意事项

1. 当前会话不会自动加载刚安装的新 skill，必须 **重启 Codex**。
2. 如果 `~/.agents/skills/superpowers` 是坏链接，需要先修复再使用。
3. `superpowers` 是全局接入，不是 PCUC 仓库私有依赖。
4. 如果后续你希望把某些工作流写死到本仓库，再考虑在仓库内增加专门的使用约定或本地 skill。
