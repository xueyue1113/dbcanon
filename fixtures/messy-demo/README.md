# messy-demo

这是虚构的 SQLite 验证库，用来检验语义层构建规则，不是客户数据。

## 四类陷阱

- customers.cust_id、orders.customer_no、order_refunds.kh_id：名称不同，但都指向客户编号候选。
- orders.amount 和 order_refunds.amount：注释都为“金额”，但分别属于订单和退款，不应仅凭注释合并。
- status、remark、created_at：低信息或通用注释，不应单独触发合并。
- 两个视图都输出 sales_amount，但来源和算法不同，应形成口径冲突候选。

## 文件

- schema.sql：建表和视图。
- seed.sql：少量虚构数据。
- demo.db：由 `schema.sql` 和 `seed.sql` 生成的本地示例库（生成物，已忽略 Git）；命令：`python -c "import sqlite3; c=sqlite3.connect('demo.db'); c.executescript(open('schema.sql', encoding='utf-8').read()); c.executescript(open('seed.sql', encoding='utf-8').read()); c.commit()"`，请在 `fixtures/messy-demo` 目录执行。
- annotations.yaml：模拟外部注释输入。
- expected.yaml：首轮语义验收预期。
- queries/：用于指标抽取和冲突检测的 SQL。

预期结果不是“所有字段都自动归并”，而是该合并的合并、该待确认的待确认、该报问题的不静默。
