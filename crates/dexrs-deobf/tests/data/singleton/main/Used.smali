.class public final Lsg/Used;
.super Ljava/lang/Object;

.field static final I:Lsg/Used;
.field final n:I

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Lsg/Used;
    const/4 v1, 0x7
    invoke-direct {v0, v1}, Lsg/Used;-><init>(I)V
    invoke-static {v0}, Lsg/Used;->reg(Ljava/lang/Object;)V
    sput-object v0, Lsg/Used;->I:Lsg/Used;
    return-void
.end method

.method constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lsg/Used;->n:I
    return-void
.end method

.method static reg(Ljava/lang/Object;)V
    .registers 1
    return-void
.end method
