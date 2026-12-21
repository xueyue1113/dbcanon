SET @sql = CONCAT('INSERT INTO dw.dwd_dynamic SELECT id FROM ods_order');
PREPARE stmt FROM @sql;
EXECUTE stmt;

INSERT INTO dw.dwd_static (order_id)
SELECT o.id FROM ods_order o;

INSERT INTO dw.dwd_wildcard
SELECT * FROM ods_order;
