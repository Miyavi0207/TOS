# 基线

- Git HEAD：296ec529bcc0be81c02141beff5738c6e0610711
- Alien 源码根：source/Alien-main
- DBFS2 CE 源码 SHA256（当前改动后的 ce.rs）：2aac48469466ce39c6ac2fd00eb3489b2d0b700b38c1d3f0f99bcc3f2064438b
- 本轮任务书 SHA256：2468136e1a11565375381b1bb28cc2d4d89876c2b356c2d72389e9d504c81a1d
- 工作树基线在本分支创建时与 HEAD 一致。当前改动集中在 DBFS2、adapter 和 kernel fs 模块。
- source/Alien-main 本身没有独立 Git 元数据，不能把它报告成独立仓库。真实 Git 基线是外层 TOS 仓库的 296ec529bcc0be81c02141beff5738c6e0610711。
