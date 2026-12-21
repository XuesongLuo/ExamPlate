# ExamPlate / ExamJudge 开发入口

换机或首次接手先读 [开发交接](docs/开发交接.md) 顶部的当前基线，再看 [任务台账](Rust机房考试系统_项目需求与开发进度.md) 和 [T30 第三阶段记录](reports/T30第三阶段.md)。当前优先继续 Windows ExamJudge，ExamPlate 已通过本机回归，真实机房验收仍待安排。

- ExamPlate 出题、收卷、导出原始答卷和 .examzip。正式评分只在 ExamJudge 工作库中发生。保持重开档案不重判、教师改分不被覆盖。
- 两个程序来自同一 Rust 构建，按 EXE 文件名分工。网页嵌入二进制，改动 web 后先构建前端，再编译 Rust，重新复制 ExamJudge.exe。
- 新机用 PowerShell 7 运行 `./scripts/setup-dev.ps1 -WithBrowser`。原机 .tools 不在仓库内。回归命令和机器条件见交接文档。测试共用 8080、8081，串行运行。
- 开发验证用合成数据及模拟接口。保留当前可信样例执行限制。不要提交学生数据、档案工作库、编译器、令牌或本地构建产物。
