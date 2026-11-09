.class public Lr8/Ou$C;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Ou;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "C"
.end annotation

.field final synthetic this$0:Lr8/Ou;

.method public constructor <init>(Lr8/Ou;)V
    .registers 2
    iput-object p1, p0, Lr8/Ou$C;->this$0:Lr8/Ou;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public get()I
    .registers 2
    iget-object v0, p0, Lr8/Ou$C;->this$0:Lr8/Ou;
    iget v0, v0, Lr8/Ou;->id:I
    return v0
.end method
