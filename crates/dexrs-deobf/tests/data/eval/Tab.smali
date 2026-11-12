.class public Lt/Tab;
.super Ljava/lang/Object;

.field public static V:I
.field public static KEY:[B
.field public static S:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 3
    const/4 v0, 5
    sput v0, Lt/Tab;->V:I
    const/4 v0, 3
    new-array v0, v0, [B
    fill-array-data v0, :key
    sput-object v0, Lt/Tab;->KEY:[B
    invoke-static {}, Lt/Tab;->init$0()V
    const-string v1, "unused"
    invoke-static {v1}, Lt/Tab;->opaque(Ljava/lang/String;)V
    if-eqz v0, :end
    const-string v2, "late"
    sput-object v2, Lt/Tab;->S:Ljava/lang/String;
    :end
    return-void
    :key
    .array-data 1
        0x1t
        0x2t
        0x3t
    .end array-data
.end method

.method static init$0()V
    .registers 2
    const-string v0, "early"
    sput-object v0, Lt/Tab;->S:Ljava/lang/String;
    return-void
.end method

.method static native opaque(Ljava/lang/String;)V
.end method

.method public static guarded()V
    .registers 2
    :try_start
    invoke-static {}, Lt/Tab;->init$0()V
    const-string v0, "x"
    invoke-static {v0}, Lt/Tab;->opaque(Ljava/lang/String;)V
    :try_end
    .catch Ljava/lang/Throwable; {:try_start .. :try_end} :handler
    return-void
    :handler
    move-exception v1
    return-void
.end method
