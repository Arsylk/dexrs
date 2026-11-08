# Rx: `record Rx(String s, int i) { Rx { s = s.trim(); } Rx(int i, String s) { this(s, i); } }`
# in d8's java.lang.Record shape without accessors or names. Neither constructor stores
# every parameter unchanged and toString passes no names, so the order comes from step 3
# (stores and types). The non-canonical (int, String) constructor sorts first and stores
# nothing; it starts with this(..), so it cannot be the canonical one: components s, i,
# canonical Rx(String, int).
.class public final Lt/Rx;
.super Ljava/lang/Record;
.source "Rx.java"

.field private final i:I
.field private final s:Ljava/lang/String;

.method public constructor <init>(ILjava/lang/String;)V
    .registers 3
    invoke-direct {p0, p2, p1}, Lt/Rx;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lt/Rx;->s:Ljava/lang/String;
    iput p2, p0, Lt/Rx;->i:I
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 2
    const-string v0, "Rx"
    return-object v0
.end method
