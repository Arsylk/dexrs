.class public Lbl/ThnIo;
.super Lbl/NioT;

.method public constructor <init>()V
    .registers 2
    const-string v0, "s"
    invoke-direct {p0, v0}, Lbl/NioT;-><init>(Ljava/lang/String;)V
    return-void
.end method

# R8 proved it never called: super(..) goes through NioT(String), which declares nothing.
.method private constructor <init>(J)V
    .registers 4
    const/4 v0, 0x0
    throw v0
.end method
