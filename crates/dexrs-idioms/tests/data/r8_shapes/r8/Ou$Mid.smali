.class public Lr8/Ou$Mid;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Ou;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "Mid"
.end annotation

.field final synthetic this$0:Lr8/Ou;

.method public constructor <init>(Lr8/Ou;)V
    .registers 2
    iput-object p1, p0, Lr8/Ou$Mid;->this$0:Lr8/Ou;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# No class between Mid and Ou has C as a member: `new C()` binds Ou.this.
.method public make()Lr8/Ou$C;
    .registers 3
    new-instance v1, Lr8/Ou$C;
    iget-object v0, p0, Lr8/Ou$Mid;->this$0:Lr8/Ou;
    invoke-direct {v1, v0}, Lr8/Ou$C;-><init>(Lr8/Ou;)V
    return-object v1
.end method
