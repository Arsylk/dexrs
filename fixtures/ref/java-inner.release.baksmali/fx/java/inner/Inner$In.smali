.class public Lfx/java/inner/Inner$In;
.super Ljava/lang/Object;
.source "Inner.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/inner/Inner;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "In"
.end annotation


# instance fields
.field final synthetic this$0:Lfx/java/inner/Inner;


# direct methods
.method public constructor <init>(Lfx/java/inner/Inner;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8010
        }
        names = {
            "this$0"
        }
    .end annotation

    .line 37
    iput-object p1, p0, Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method outer()Lfx/java/inner/Inner;
    .registers 1

    .line 49
    iget-object p0, p0, Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;

    return-object p0
.end method

.method read()I
    .registers 2

    .line 39
    iget-object v0, p0, Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;

    invoke-static {v0}, Lfx/java/inner/Inner;->-$$Nest$fgetsecret(Lfx/java/inner/Inner;)I

    move-result v0

    iget-object p0, p0, Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;

    invoke-static {p0}, Lfx/java/inner/Inner;->-$$Nest$mpriv(Lfx/java/inner/Inner;)I

    move-result p0

    add-int/2addr v0, p0

    invoke-static {}, Lfx/java/inner/Inner;->-$$Nest$sfgettag()Ljava/lang/String;

    move-result-object p0

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    add-int/2addr v0, p0

    return v0
.end method

.method write(I)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "v"
        }
    .end annotation

    .line 43
    iget-object p0, p0, Lfx/java/inner/Inner$In;->this$0:Lfx/java/inner/Inner;

    invoke-static {p0, p1}, Lfx/java/inner/Inner;->-$$Nest$fputsecret(Lfx/java/inner/Inner;I)V

    .line 44
    const-string p0, "changed"

    invoke-static {p0}, Lfx/java/inner/Inner;->-$$Nest$sfputtag(Ljava/lang/String;)V

    return-void
.end method
