.class public final Lr8/C9;
.super Lr8/B9;

.field public final f:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    iput-object p1, p0, Lr8/C9;->f:Ljava/lang/String;
    invoke-direct {p0}, Lr8/B9;-><init>()V
    return-void
.end method

.method public get()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lr8/C9;->f:Ljava/lang/String;
    return-object v0
.end method
