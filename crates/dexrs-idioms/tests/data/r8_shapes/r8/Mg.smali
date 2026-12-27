.class public Lr8/Mg;
.super Lr8/MgBase;

# R8's class merging (chatgpt gf00, k61): the branches of one constructor call the same
# superclass constructor with their own arguments, after a store.

.field public final g:I

.method public constructor <init>(I)V
    .registers 4
    iput p1, p0, Lr8/Mg;->g:I
    packed-switch p1, :table
    const/16 v0, 0x9
    invoke-static {v0}, Lr8/NC;->v(I)Ljava/lang/String;
    move-result-object v0
    const/4 v1, 0x6
    invoke-direct {p0, v0, v1}, Lr8/MgBase;-><init>(Ljava/lang/String;I)V
    return-void
    :one
    const-string v0, "one"
    const/4 v1, 0x6
    invoke-direct {p0, v0, v1}, Lr8/MgBase;-><init>(Ljava/lang/String;I)V
    invoke-virtual {p0}, Lr8/Mg;->init()V
    return-void
    nop
    :table
    .packed-switch 0x1
        :one
    .end packed-switch
.end method

.method public final init()V
    .registers 1
    return-void
.end method
