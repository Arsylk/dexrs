.class public Lr8/C6;
.super Lr8/IntBase;

.method public constructor <init>(Ljava/lang/String;Ljava/lang/Integer;)V
    .registers 4
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I
    move-result v0
    add-int/lit8 v0, v0, 0x1
    invoke-direct {p0, v0}, Lr8/IntBase;-><init>(I)V
    return-void
.end method
