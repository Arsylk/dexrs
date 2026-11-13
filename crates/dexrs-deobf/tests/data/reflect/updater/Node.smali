# An AtomicReferenceFieldUpdater held in a static (kotlinx, guava): its writes resolve to
# Node.next through the holder UPD.
.class public final Lp/Node;
.super Ljava/lang/Object;

.field volatile next:Ljava/lang/Object;
.field static final UPD:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;
.field static final T:[I

.method static constructor <clinit>()V
    .registers 3
    const-class v0, Lp/Node;
    const-class v1, Ljava/lang/Object;
    const-string v2, "next"
    invoke-static {v0, v1, v2}, Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;
    move-result-object v0
    sput-object v0, Lp/Node;->UPD:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;
    const/4 v0, 0x2
    new-array v0, v0, [I
    fill-array-data v0, :d
    sput-object v0, Lp/Node;->T:[I
    return-void
    :d
    .array-data 4
        0x4
        0x5
    .end array-data
.end method

.method public cas(Ljava/lang/Object;Ljava/lang/Object;)Z
    .registers 4
    sget-object v0, Lp/Node;->UPD:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;
    invoke-virtual {v0, p0, p1, p2}, Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;->compareAndSet(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method
