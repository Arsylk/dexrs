# Candidates that differ only in return type, neither synthetic, and a field name declared
# twice (smali and obfuscators allow both).
.class public Lr/Amb;
.super Ljava/lang/Object;

.field public x:I
.field public x:J

.method public q()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method

.method public q()J
    .registers 2
    const-wide/16 v0, 0x1
    return-wide v0
.end method
