.class public Lr8/PO$In;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/PO;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "In"
.end annotation

.field public final synthetic a:Lr8/PO;
.field public final k:I

.method public constructor <init>(Lr8/PO;I)V
    .registers 3
    iput-object p1, p0, Lr8/PO$In;->a:Lr8/PO;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p2, p0, Lr8/PO$In;->k:I
    return-void
.end method

.method public get()I
    .registers 3
    iget-object v0, p0, Lr8/PO$In;->a:Lr8/PO;
    iget v0, v0, Lr8/PO;->v:I
    iget v1, p0, Lr8/PO$In;->k:I
    add-int/2addr v0, v1
    return v0
.end method
