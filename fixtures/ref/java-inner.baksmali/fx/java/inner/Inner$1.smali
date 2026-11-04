.class Lfx/java/inner/Inner$1;
.super Ljava/lang/Object;
.source "Inner.java"

# interfaces
.implements Lfx/java/inner/Inner$Op;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/java/inner/Inner;->anonymous(I)Lfx/java/inner/Inner$Op;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation


# instance fields
.field private calls:I

.field final synthetic this$0:Lfx/java/inner/Inner;

.field final synthetic val$k:I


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
            "val$k"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 64
    iput p2, p0, Lfx/java/inner/Inner$1;->val$k:I

    iput-object p1, p0, Lfx/java/inner/Inner$1;->this$0:Lfx/java/inner/Inner;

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

    .line 69
    iget v0, p0, Lfx/java/inner/Inner$1;->calls:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/inner/Inner$1;->calls:I

    .line 70
    iget v0, p0, Lfx/java/inner/Inner$1;->val$k:I

    add-int/2addr v0, p1

    iget-object v1, p0, Lfx/java/inner/Inner$1;->this$0:Lfx/java/inner/Inner;

    invoke-static {v1}, Lfx/java/inner/Inner;->-$$Nest$fgetsecret(Lfx/java/inner/Inner;)I

    move-result v1

    add-int/2addr v0, v1

    iget v1, p0, Lfx/java/inner/Inner$1;->calls:I

    add-int/2addr v0, v1

    return v0
.end method
