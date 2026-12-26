# 基线

- Git HEAD：$head
- Alien 源码根：source/Alien-main
- DBFS2 CE 源码 SHA256（当前改动后的 ce.rs）：$srcHash
- Agent 文档 SHA256：$agentHash
- 工作树基线在本分支创建时与 HEAD 一致。当前改动集中在 DBFS2、adapter 和 kernel fs 模块。
- source/Alien-main 本身没有独立 Git 元数据，不能把它报告成独立仓库。真实 Git 基线是外层 TOS 仓库的 $head。
