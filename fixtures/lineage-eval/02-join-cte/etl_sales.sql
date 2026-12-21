CREATE TABLE ods_order (
  id INT,
  customer_id INT,
  amount DECIMAL(12,2)
);

CREATE TABLE dim_customer (
  id INT,
  name TEXT
);

INSERT INTO dw.dws_sales (order_id, customer_name, total_amount)
SELECT o.id, c.name, SUM(o.amount)
FROM ods_order o
JOIN dim_customer c ON c.id = o.customer_id
GROUP BY o.id, c.name;

INSERT INTO dw.ads_daily (customer_name, total_amount)
WITH base AS (
  SELECT o.id AS order_id, o.customer_id, o.amount
  FROM ods_order o
),
joined AS (
  SELECT b.order_id, c.name AS customer_name, b.amount
  FROM base b
  JOIN dim_customer c ON c.id = b.customer_id
)
SELECT j.customer_name, SUM(j.amount) AS total_amount
FROM joined j
GROUP BY j.customer_name;
