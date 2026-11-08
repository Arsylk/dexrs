.class public Lr8/SD;
.super Lr8/SB;

.field public final f:Ljava/lang/String;

.field public static last:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;Ljava/lang/Object;)V
    .registers 3
    iput-object p1, p0, Lr8/SD;->f:Ljava/lang/String;
    invoke-direct {p0, p2}, Lr8/SB;-><init>(Ljava/lang/Object;)V
    return-void
.end method

.method protected finalize()V
    .registers 2
    iget-object v0, p0, Lr8/SD;->f:Ljava/lang/String;
    sput-object v0, Lr8/SD;->last:Ljava/lang/String;
    return-void
.end method
