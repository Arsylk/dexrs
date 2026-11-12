.class public Lbl/Thn3;
.super Lbl/NB3;

.method public constructor <init>()V
    .registers 4
    const/4 v0, 0x1
    const-wide/16 v1, 0x2
    invoke-direct {p0, v0, v1, v2}, Lbl/NB3;-><init>(BJ)V
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;)V
    .registers 3
    const/4 v0, 0x0
    throw v0
.end method
