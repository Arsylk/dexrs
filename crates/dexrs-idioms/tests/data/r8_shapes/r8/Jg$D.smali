.class public Lr8/Jg$D;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

# mobywatel jg.c$d: `Objects.requireNonNull(outer)` before the store of the outer instance.

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Jg;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4
    name = "D"
.end annotation

.field final synthetic a:Lr8/Jg;

.method public constructor <init>(Lr8/Jg;)V
    .registers 2
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    iput-object p1, p0, Lr8/Jg$D;->a:Lr8/Jg;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final run()V
    .registers 3
    iget-object v0, p0, Lr8/Jg$D;->a:Lr8/Jg;
    const/4 v1, 0x1
    iput v1, v0, Lr8/Jg;->n:I
    return-void
.end method
