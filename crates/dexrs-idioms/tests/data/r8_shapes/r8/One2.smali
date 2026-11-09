.class final enum Lr8/One2;
.super Ljava/lang/Enum;

# One with a constructor passing another name than the constant's: name() would differ.
.implements Ljava/util/concurrent/Executor;
.field public static final enum a:Lr8/One2;
.field private static final synthetic b:[Lr8/One2;
.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lr8/One2;
    const-string v1, "INSTANCE"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/One2;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/One2;->a:Lr8/One2;
    filled-new-array {v0}, [Lr8/One2;
    move-result-object v0
    sput-object v0, Lr8/One2;->b:[Lr8/One2;
    return-void
.end method
.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    const-string p1, "OTHER"
    const/4 p2, 0x0
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
.method public static values()[Lr8/One2;
    .registers 1
    sget-object v0, Lr8/One2;->b:[Lr8/One2;
    invoke-virtual {v0}, [Lr8/One2;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/One2;
    return-object v0
.end method
.method public final execute(Ljava/lang/Runnable;)V
    .registers 2
    invoke-interface {p1}, Ljava/lang/Runnable;->run()V
    return-void
.end method
.method public final toString()Ljava/lang/String;
    .registers 2
    const-string v0, "MoreExecutors.directExecutor()"
    return-object v0
.end method
