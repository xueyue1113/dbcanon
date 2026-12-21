CREATE TABLE ods_order (
  id INT,
  amount DECIMAL(12,2),
  customer_id INT
);

CREATE TABLE dw.dwd_order (
  order_id INT,
  total_amount DECIMAL(12,2)
);

INSERT INTO dw.dwd_order (order_id, total_amount)
SELECT o.id, SUM(o.amount)
FROM ods_order o
GROUP BY o.id;
