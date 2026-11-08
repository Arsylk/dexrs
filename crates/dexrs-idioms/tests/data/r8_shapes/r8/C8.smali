.class public Lr8/C8;
.super Lr8/S8;

.field public f:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    iput-object p1, p0, Lr8/C8;->f:Ljava/lang/String;
    invoke-direct {p0}, Lr8/S8;-><init>()V
    return-void
.end method

.method public foo()V
    .registers 2
    iget-object v0, p0, Lr8/C8;->f:Ljava/lang/String;
    sput-object v0, Lr8/Reg;->seen:Ljava/lang/String;
    return-void
.end method
