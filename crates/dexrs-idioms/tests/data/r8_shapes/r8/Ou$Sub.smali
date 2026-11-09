.class public Lr8/Ou$Sub;
.super Lr8/Ou;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Ou;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "Sub"
.end annotation

.field final synthetic this$0:Lr8/Ou;

.method public constructor <init>(Lr8/Ou;)V
    .registers 3
    iput-object p1, p0, Lr8/Ou$Sub;->this$0:Lr8/Ou;
    const/4 v0, 0x2
    invoke-direct {p0, v0}, Lr8/Ou;-><init>(I)V
    return-void
.end method

# Kotlin's `this@Ou.C()` (or javac's Ou.this.new C() without its null check): the creation
# binds the enclosing Ou, where an unqualified `new C()` would bind this Sub, which inherits C.
.method public make()Lr8/Ou$C;
    .registers 3
    new-instance v1, Lr8/Ou$C;
    iget-object v0, p0, Lr8/Ou$Sub;->this$0:Lr8/Ou;
    invoke-direct {v1, v0}, Lr8/Ou$C;-><init>(Lr8/Ou;)V
    return-object v1
.end method
