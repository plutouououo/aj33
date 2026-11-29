-- QRIS dipisah dari e-wallet karena dananya cair ke rekening lewat penyedia QRIS, bukan saldo dompet digital; transaksi lama tetap 'ewallet'.
ALTER TABLE "transactions" DROP CONSTRAINT "transactions_payment_method_check";
ALTER TABLE "transactions" ADD CONSTRAINT "transactions_payment_method_check"
    CHECK (payment_method IN ('cash', 'transfer', 'qris', 'ewallet'));
