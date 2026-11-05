.class Lfx/java/inner/Inner$2;
.super Lfx/java/inner/Inner$Nested;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/java/inner/Inner;->anonymousSubclass()Lfx/java/inner/Inner$Nested;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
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

    .line 77
    iput-object p1, p0, Lfx/java/inner/Inner$2;->this$0:Lfx/java/inner/Inner;

    invoke-direct {p0}, Lfx/java/inner/Inner$Nested;-><init>()V

    return-void
.end method


# virtual methods
.method public twice(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    shl-int/lit8 p1, p1, 0x2

    return p1
.end method
