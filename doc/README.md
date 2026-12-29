# PCUC 开发者文档索引

这个文件是开发者入口，作用只有两个：

1. 给出当前 `doc/` 下每份文档的可点击路径
2. 说明每份文档各自负责什么，避免读错文档或重复维护

## 产品文档

| 路径 | 内容说明 |
| --- | --- |
| [doc/developer-onboarding.md](./developer-onboarding.md) | 新开发者上手引导。按“先产品边界、再验证结论、再 contracts、再 sidecar、再 recorder”的顺序带读仓库，适合第一次接手项目的人。 |
| [doc/product/prd.md](./product/prd.md) | 产品需求文档。定义 PCUC 的目标用户、核心价值、MVP 边界、数据模型和成功指标。看“这个产品到底要做什么”，先读这里。 |
| [doc/product/tech-stack.md](./product/tech-stack.md) | 技术栈与架构方案。定义推荐的分层架构、主链路技术选型、sidecar/provider 策略和长期技术取舍。看“为什么这样设计”，读这里。 |
| [doc/product/roadmap.md](./product/roadmap.md) | 分阶段路线图。把项目拆成 `Phase 0` 到 `Phase 5`，说明每阶段目标、交付物、完成标准和风险。看“先做什么、后做什么”，读这里。 |
| [doc/product/future-features.md](./product/future-features.md) | MVP 之后的功能池。记录浏览器事件、WHEA、规则引擎、会话对比等未来候选项，用来避免把未来想法误当成当前承诺。 |

## 桌面 UI 文档

| 路径 | 内容说明 |
| --- | --- |
| [apps/desktop/docs/session-review-target.md](../apps/desktop/docs/session-review-target.md) | 桌面端 `Phase 2` 目标界面说明。定义回看工作台的页面结构、交互分层、所需读取对象，以及当前实现与目标的差距。 |

## 执行文档

| 路径 | 内容说明 |
| --- | --- |
| [doc/execution/phase-0/design.md](./execution/phase-0/design.md) | `Phase 0` 的决策关口设计文档。定义验证目标、范围内/范围外、验收口径和风险处理方式。看“Phase 0 为什么这样切”，读这里。 |
| [doc/execution/phase-0/execution-plan.md](./execution/phase-0/execution-plan.md) | `Phase 0` 的细化执行计划。是按任务和步骤展开的落地计划，适合直接照着推进 PoC 和基础骨架。 |
| [doc/execution/phase-0/validation-report.md](./execution/phase-0/validation-report.md) | `Phase 0` 与当前机器验证报告。记录实机环境、测试结果、Windows/WSL 证据、厂商 SDK 验证结论和当前稳定/不稳定项。看“什么已经被证实”，优先读这里。 |
| [doc/execution/phase-1/power-execution-plan.md](./execution/phase-1/power-execution-plan.md) | `Phase 1` 当前最关键的执行文档。聚焦 CPU/GPU power accuracy、provider 优先级、AMD/Intel 官方路径、实机闭环和 deferred TODOs。当前继续做功耗与精度收敛，主要看这里。 |
| [doc/execution/phase-2/design.md](./execution/phase-2/design.md) | `Phase 2` 的设计关口文档。定义当前回看链路的实际基线、范围边界、核心决策、目标数据对象，并明确当前已落地的 host truth、默认视图数据诚实、兼容式 raw schema 迁移状态。 |
| [doc/execution/phase-2/execution-plan.md](./execution/phase-2/execution-plan.md) | `Phase 2` 的执行计划。把当前实际工作重排为“现有 `/review-*` 稳定化、Windows host 数据质量修复、兼容式 raw schema 重构、最小 analysis/export 工件”四条主线，并标记各工作流当前已完成与未完成项。 |

## 环境与接入

| 路径 | 内容说明 |
| --- | --- |
| [doc/api.md](./api.md) | 录制器的本机接口、启动脚本和逐核调校数据说明。 |
| [doc/setup/dependency-tracker.md](./setup/dependency-tracker.md) | 依赖与外部软件追踪。区分“仓库已落代码依赖”和“运行时外部软件/SDK/驱动”，并记录当前机器的已安装状态。看“需要装什么、哪些只是规划”，读这里。 |
| [doc/setup/superpowers-setup.md](./setup/superpowers-setup.md) | `superpowers` skills 接入说明。记录当前机器如何把 `obra/superpowers` 接到 Codex，以及后续如何更新和排障。 |

## 存档资料

| 路径 | 内容说明 |
| --- | --- |
| [doc/archive/original-conversation-plan.json](./archive/original-conversation-plan.json) | 早期对话与规划存档。保留原始讨论上下文，适合溯源历史判断，但不应直接替代当前执行文档。 |

## 推荐阅读顺序

1. [doc/developer-onboarding.md](./developer-onboarding.md)：第一次接手仓库，先看这份带路文档。
2. [doc/product/prd.md](./product/prd.md)：再确认产品边界、MVP 和目标用户。
3. [doc/product/tech-stack.md](./product/tech-stack.md)：确认主架构和技术取舍。
4. [doc/product/roadmap.md](./product/roadmap.md)：确认当前阶段在整个项目里的位置。
5. [doc/execution/phase-0/validation-report.md](./execution/phase-0/validation-report.md)：看当前机器上已经验证成立了什么。
6. [doc/execution/phase-1/power-execution-plan.md](./execution/phase-1/power-execution-plan.md)：继续当前 Phase 1 实施时，直接看这份。
7. [doc/execution/phase-2/design.md](./execution/phase-2/design.md)：进入回看工作台设计与数据重构时，先看边界和决策。
8. [doc/execution/phase-2/execution-plan.md](./execution/phase-2/execution-plan.md)：确认当前 `Phase 2` 到底先做哪几条主线，再开始执行。
9. [doc/setup/dependency-tracker.md](./setup/dependency-tracker.md)：涉及 SDK、驱动、外部运行时时再补看这份。

## 维护规则

1. `doc/` 下新增文档时，要同步把路径和一句职责说明补到这里。
2. 文档职责变化时，要优先改这里的描述，避免索引和正文脱节。
3. 执行结论以 `execution/*` 为准，产品意图以 `product/*` 为准，环境前提以 `setup/*` 为准。
