.class Lfx/java/inner/Inner$1LocalOp;
.super Ljava/lang/Object;
.source "Inner.java"

# interfaces
.implements Lfx/java/inner/Inner$Op;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/java/inner/Inner;->local(I)Lfx/java/inner/Inner$Op;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = "LocalOp"
.end annotation


# instance fields
.field final synthetic this$0:Lfx/java/inner/Inner;

.field final synthetic val$base:I


# direct methods
.method constructor <init>(Lfx/java/inner/Inner;I)V
    .registers 3
    .param p1, "this$0"    # Lfx/java/inner/Inner;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8010,
            0x1010
        }
        names = {
            "this$0",
            "val$base"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 88
    iput p2, p0, Lfx/java/inner/Inner$1LocalOp;->val$base:I

    iput-object p1, p0, Lfx/java/inner/Inner$1LocalOp;->this$0:Lfx/java/inner/Inner;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public apply(I)I
    .registers 4
    .param p1, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 91
    iget v0, p0, Lfx/java/inner/Inner$1LocalOp;->val$base:I

    mul-int/2addr v0, p1

    iget-object v1, p0, Lfx/java/inner/Inner$1LocalOp;->this$0:Lfx/java/inner/Inner;

    invoke-static {v1}, Lfx/java/inner/Inner;->-$$Nest$fgetsecret(Lfx/java/inner/Inner;)I

    move-result v1

    add-int/2addr v0, v1

    return v0
.end method
