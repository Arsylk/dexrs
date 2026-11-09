.class public final Lr8/CP;
.super Ljava/lang/Object;

# A copy constructor reading the fields of its parameter interleaved with `new` copies
# (mobywatel cc.i0.<init>(String, i0), WorkSpec's).

.field public final a:Ljava/lang/String;
.field public final b:Ljava/util/List;
.field public final c:Ljava/util/List;

.method public constructor <init>(Ljava/lang/String;Ljava/util/List;Ljava/util/List;)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/CP;->a:Ljava/lang/String;
    iput-object p2, p0, Lr8/CP;->b:Ljava/util/List;
    iput-object p3, p0, Lr8/CP;->c:Ljava/util/List;
    return-void
.end method

.method public constructor <init>(Lr8/CP;)V
    .registers 6
    iget-object v0, p1, Lr8/CP;->a:Ljava/lang/String;
    new-instance v1, Ljava/util/ArrayList;
    iget-object v2, p1, Lr8/CP;->b:Ljava/util/List;
    invoke-direct {v1, v2}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V
    new-instance v3, Ljava/util/ArrayList;
    iget-object v2, p1, Lr8/CP;->c:Ljava/util/List;
    invoke-direct {v3, v2}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V
    invoke-direct {p0, v0, v1, v3}, Lr8/CP;-><init>(Ljava/lang/String;Ljava/util/List;Ljava/util/List;)V
    return-void
.end method
