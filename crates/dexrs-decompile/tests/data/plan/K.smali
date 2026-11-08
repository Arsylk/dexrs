# A static initialiser raising IOException, which it cannot declare.
.class public Lt/K;
.super Ljava/lang/Object;

.field public static s:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 1
    invoke-static {}, Lt/T;->io()V
    const-string v0, "k"
    sput-object v0, Lt/K;->s:Ljava/lang/String;
    return-void
.end method
