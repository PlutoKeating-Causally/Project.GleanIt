# 记忆：向 Hindsight 与 Graphiti 借了什么

对照的是 2026-12-27 当天的公开源码：[Hindsight `fc7ea87`](https://github.com/vectorize-io/hindsight/tree/fc7ea87f381ddba852e4038da6d8fb1539415ec7) 与 [Graphiti `6a2a9da`](https://github.com/getzep/graphiti/tree/6a2a9daa06ea75c8e6f3aec362aba04273db78a9)。
「他们怎么做」一栏转述原文或源码，其余两栏是我们的判断。没有搬用任何代码，也没有在同一套题上比过分数。

## 借来的

| 他们怎么做 | 我们借了什么 | 改在哪里，为什么 |
| --- | --- | --- |
| Graphiti 的每条关系分开存「事实从何时成立、何时不再成立」（`valid_at`、`invalid_at`）与「何时被系统作废」（`expired_at`）。[edges.py](https://github.com/getzep/graphiti/blob/6a2a9daa06ea75c8e6f3aec362aba04273db78a9/graphiti_core/edges.py) | 得知的时间与事情本身的时间分开：`happens_from_ms`、`happens_until_ms` | 将来的安排，Graphiti 的提示词要求把日期留在文字里，`valid_at` 用说话的时间。[extract_edges.py](https://github.com/getzep/graphiti/blob/6a2a9daa06ea75c8e6f3aec362aba04273db78a9/graphiti_core/prompts/extract_edges.py) 我们把日期写进字段：过了那天，不用再问模型就能改说成过去 |
| 新旧说法矛盾时，先比两者成立的时间；旧的早于新的才标为失效，记录留着。[edge_operations.py](https://github.com/getzep/graphiti/blob/6a2a9daa06ea75c8e6f3aec362aba04273db78a9/graphiti_core/utils/maintenance/edge_operations.py) | 旧说法让位、不删，还能问某一天的说法；后得知的旧事不盖过新事 | 改动要附用户的原话。旧版本是签名链上的一环，抹除只由用户决定 |
| Hindsight 分别记 `occurred_start`、`occurred_end` 与 `mentioned_at`。[types.py](https://github.com/vectorize-io/hindsight/blob/fc7ea87f381ddba852e4038da6d8fb1539415ec7/hindsight-api-slim/hindsight_api/engine/retain/types.py) | 同一个想法，没有日子的事就不带字段 | 旧版本读到新字段会略过，已有的签名不变 |
| Hindsight 把新近程度做成乘数，只微调相关度，默认上下 10%。[retrieval.md](https://github.com/vectorize-io/hindsight/blob/fc7ea87f381ddba852e4038da6d8fb1539415ec7/hindsight-docs/docs/developer/retrieval.md) | 淡出也是乘数，不删也不藏 | 按「多久没派上用场」算，不按写下的时间：老约定常用就不该淡。只影响自动带入，主动查不受影响 |

## 没借的

| 他们怎么做 | 为什么没借 |
| --- | --- |
| Hindsight 召回时并行跑语义、关键词、图谱、时间四路，再用交叉编码器重排（同上 retrieval.md） | 要在本机带向量与重排模型。安装包有体积上限，钩子要在一句话的工夫里答完。目前靠词、同义说法和多种问法，漏掉的部分见 [召回评测](bench/recall-paraphrase-2026-12-27.md) |
| Hindsight 写入时由大模型抽取事实、实体与关系。[README](https://github.com/vectorize-io/hindsight/blob/fc7ea87f381ddba852e4038da6d8fb1539415ec7/README.md) | 后台程序自己不调用模型。抽取交给用户已经装好的编程工具，在回想时做 |
| Graphiti 自己开源的部分要用户自备图数据库和一个大模型的密钥。[README](https://github.com/getzep/graphiti/blob/6a2a9daa06ea75c8e6f3aec362aba04273db78a9/README.md) | 装好就要能用，不让人再备数据库和密钥。我们的规模是一个人的往事，SQLite 够用 |
| 两者都把外部文档写进同一个记忆库 | 外部资料里的话不是用户说的。`glit source` 只在本机建索引，查到时标明出处，不进海，也改不了他是谁 |

## 还差什么

- 别人的召回分数和我们的不能直接比：题目、语言和模型都不同。
- 外部资料只按词查，没有同义问法的专门评测。
