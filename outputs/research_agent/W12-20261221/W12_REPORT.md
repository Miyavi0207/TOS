# W12 — Related Work 与 Novelty

## 1. 任务目标

审查旧 novelty review，补充计划指定的相关工作，按机制比较并核对继承关系。

## 2. 当前证据

旧评述位于 W01 源包的 outputs/研究执行/agent-runs/20261219T012415Z/agent-novelty-review.md。W03 的 ticket ON/OFF 对照说明所测同根数据原子性不依赖 ticket，现有自动恢复逐 inode 判定。历史身份查询需要额外记录保留与唯一性契约。

## 3. 证据缺口与旧评述修正

旧评述漏列 AMINO、Inversion 和 exF2FS 等直接相关工作。OptFS 应为 SOSP 2013。CCFS 的 TOS 2017 论文提出 stream 顺序抽象。旧评述关于自动按 ticket 裁决的描述须撤回。不能把数据库支撑文件系统、跨 inode 提交或减少 flush 本身作为首创。

## 4. 执行方案

逐项核对正式出版页、作者论文或官方文档，记录题名、作者、年份、发表地、机制、边界和恢复差异。完整结果见 RELATED_WORK.md。克隆用户此前提供的 Godones/dbfs-doc 以核实继承材料，固定提交 b43d225b91bff8d501d514c13afa638193250445。

## 5. 风险

Komainu 尚未定位到对应论文。Oracle iFS 的公开介绍不足以确定事务恢复细节。IFS 暂按 Inversion 解释。在线检索不能证明不存在其他同类工作。没有新增实验或 QEMU 启动。

## 6. 执行结果

覆盖计划列出的 16 个名称。TxFS、T2FS、CFS、OptFS、CCFS、ALICE、exF2FS、DurableFS、AMINO、Inversion、SquirrelFS 为主要技术文献。SQLite 使用官方文档。Oracle iFS 使用产品文档。Capybara 和 BreezeFS 属外围相关工作。Komainu 保留待识别。

最需正面对比的是 AMINO、exF2FS、TxFS 与 Inversion。项目可研究的问题是已有 DBFS2 上 inode epoch 冻结、压力写回与显式组提交的交互，以及同一持久化保证下的成本。该差异尚不足以证明独创性。

## 7. 证据路径

RELATED_WORK.md 保存来源链接与机制比较。upstream-thesis.pdf 是上述仓库 doc/undergraduate.pdf 的原样提取，首页实际为文档标题页。thesis-cover 图片用于核对标题。[固定版本正文](https://github.com/Godones/dbfs-doc/blob/b43d225b91bff8d501d514c13afa638193250445/doc/undergraduate.md)提供《基于数据库的文件系统设计与实现》。上游文件哈希见 REPORT_SHA256.csv。

## 8. 状态裁定

**PASS-WITH-LIMITATION**。相关工作审计已完成，Komainu 的预期来源仍待确认。毕设正文未明确标示作者、学校和年份，仓库账号不能替代正式作者信息。投稿前须向用户与导师确认书目信息和贡献归属。

## 9. 论文影响

继承的 Alien、DBFS2、JammDB 集成及已有文件系统功能应明确致谢和引用。上游文档第 3、4 章覆盖 DBFS 设计、FUSE 和 Alien 移植。可先引用仓库题名、固定提交与链接，正式毕设作者和学校确认后补齐。CE、ticket 与测试的贡献归属需逐项核对历史并由用户和导师确认。

候选表述为在数据库后端文件系统中协调指定 inode epoch 的耐久发布，并分析压力写回与批量提交的成本。现有证据不支持通用 ACID、自动组恢复裁决、物理掉电安全或优于既有事务文件系统的普遍结论。

CCF-C full paper 评估仍有条件。相关工作定位已明显清晰，核心新颖性须依赖与 AMINO、exF2FS 等工作的实质机制差异及已有实验的证据强度。仅有实现和测试通过无法保证达到录用标准。

## 10. 下一步建议

仅建议 W13 主张冻结，逐条标注 PROVEN、PARTIALLY PROVEN、UNSUPPORTED、OUT OF SCOPE。等待用户批准。
