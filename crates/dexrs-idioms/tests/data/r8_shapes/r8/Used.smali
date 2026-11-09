.class public Lr8/Used;
.super Ljava/lang/Thread;

.field public t:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    invoke-direct {p0, v0}, Ljava/lang/Thread;-><init>(Ljava/lang/String;)V
    iput-object v0, p0, Lr8/Used;->t:Ljava/lang/String;
    return-void
.end method
