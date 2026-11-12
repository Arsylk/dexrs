.class public Ltn/ThnAll;
.super Ltn/NioAll;

.method public constructor <init>()V
    .registers 2
    const-string v0, "s"
    invoke-direct {p0, v0}, Ltn/NioAll;-><init>(Ljava/lang/String;)V
    return-void
.end method

# R8 proved it never called; every superclass constructor declares IOException.
.method private constructor <init>(I)V
    .registers 3
    const/4 v0, 0x0
    throw v0
.end method
