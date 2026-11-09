.class public Lr8/PSub;
.super Lr8/PO$In;

# Another unit extending PO$In: javac's `o.super(3)` is `Objects.requireNonNull(o); super(o, 3)`.

.method public constructor <init>(Lr8/PO;)V
    .registers 3
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    const/4 v0, 0x3
    invoke-direct {p0, p1, v0}, Lr8/PO$In;-><init>(Lr8/PO;I)V
    return-void
.end method
