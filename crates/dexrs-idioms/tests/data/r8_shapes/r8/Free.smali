.class public Lr8/Free;
.super Lr8/IntBase;

.field public s:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    const/4 v0, 0x3
    invoke-direct {p0, v0}, Lr8/IntBase;-><init>(I)V
    iput-object p1, p0, Lr8/Free;->s:Ljava/lang/String;
    return-void
.end method
