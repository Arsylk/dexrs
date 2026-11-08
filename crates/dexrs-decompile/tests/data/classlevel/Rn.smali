# Rn: a record (java.lang.Record superclass, no accessors) whose canonical constructor
# transforms both String components, so only the names d8's toString helper call passes
# ("y;x") give the order: DEX order x, y; component order y, x.
.class public final Lt/Rn;
.super Ljava/lang/Record;
.source "Rn.java"

.field private final x:Ljava/lang/String;
.field private final y:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;Ljava/lang/String;)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lt/Rn;->y:Ljava/lang/String;
    invoke-virtual {p2}, Ljava/lang/String;->strip()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lt/Rn;->x:Ljava/lang/String;
    return-void
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 4
    const/4 v0, 0x2
    new-array v0, v0, [Ljava/lang/Object;
    iget-object v1, p0, Lt/Rn;->y:Ljava/lang/String;
    const/4 v2, 0x0
    aput-object v1, v0, v2
    iget-object v1, p0, Lt/Rn;->x:Ljava/lang/String;
    const/4 v2, 0x1
    aput-object v1, v0, v2
    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4
    invoke-direct {p0}, Lt/Rn;->$record$getFieldsAsObjects()[Ljava/lang/Object;
    move-result-object v0
    const-class v1, Lt/Rn;
    const-string v2, "y;x"
    invoke-static {v0, v1, v2}, Lt/RnHelper;->toString([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
