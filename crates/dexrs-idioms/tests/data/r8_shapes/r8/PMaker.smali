.class public final Lr8/PMaker;
.super Ljava/lang/Object;

# Another unit creating PO$In: d8's null check of the qualifier, then the creation.

.method public static make(Lr8/PO;)Lr8/PO$In;
    .registers 3
    invoke-static {p0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    new-instance v0, Lr8/PO$In;
    const/4 v1, 0x7
    invoke-direct {v0, p0, v1}, Lr8/PO$In;-><init>(Lr8/PO;I)V
    return-object v0
.end method
