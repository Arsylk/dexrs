.class Lfx/java/interfaces/Interfaces$IntOp$1;
.super Ljava/lang/Object;
.source "Interfaces.java"

# interfaces
.implements Lfx/java/interfaces/Interfaces$IntOp;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/java/interfaces/Interfaces$IntOp;->andThen(Lfx/java/interfaces/Interfaces$IntOp;)Lfx/java/interfaces/Interfaces$IntOp;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation


# instance fields
.field final synthetic this$0:Lfx/java/interfaces/Interfaces$IntOp;

.field final synthetic val$next:Lfx/java/interfaces/Interfaces$IntOp;

.field final synthetic val$self:Lfx/java/interfaces/Interfaces$IntOp;


# direct methods
.method constructor <init>(Lfx/java/interfaces/Interfaces$IntOp;Lfx/java/interfaces/Interfaces$IntOp;Lfx/java/interfaces/Interfaces$IntOp;)V
    .registers 4
    .param p1, "this$0"    # Lfx/java/interfaces/Interfaces$IntOp;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8010,
            0x1010,
            0x1010
        }
        names = {
            "this$0",
            "val$next",
            "val$self"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 105
    iput-object p2, p0, Lfx/java/interfaces/Interfaces$IntOp$1;->val$next:Lfx/java/interfaces/Interfaces$IntOp;

    iput-object p3, p0, Lfx/java/interfaces/Interfaces$IntOp$1;->val$self:Lfx/java/interfaces/Interfaces$IntOp;

    iput-object p1, p0, Lfx/java/interfaces/Interfaces$IntOp$1;->this$0:Lfx/java/interfaces/Interfaces$IntOp;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public apply(II)I
    .registers 5
    .param p1, "a"    # I
    .param p2, "b"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 108
    iget-object v0, p0, Lfx/java/interfaces/Interfaces$IntOp$1;->val$next:Lfx/java/interfaces/Interfaces$IntOp;

    iget-object v1, p0, Lfx/java/interfaces/Interfaces$IntOp$1;->val$self:Lfx/java/interfaces/Interfaces$IntOp;

    invoke-interface {v1, p1, p2}, Lfx/java/interfaces/Interfaces$IntOp;->apply(II)I

    move-result v1

    invoke-interface {v0, v1, p2}, Lfx/java/interfaces/Interfaces$IntOp;->apply(II)I

    move-result v0

    return v0
.end method
