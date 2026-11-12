.class Lfx/java/naming/Va;
.super Ljava/lang/Object;
.source "SourceFile"


# instance fields
.field tag:Ljava/lang/String;


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 146
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public h(Ljava/lang/String;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "t"
        }
    .end annotation

    .line 150
    iput-object p1, p0, Lfx/java/naming/Va;->tag:Ljava/lang/String;

    return-void
.end method

.method public varargs setTag([Ljava/lang/String;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "tags"
        }
    .end annotation

    .line 154
    array-length p1, p1

    invoke-static {p1}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;

    move-result-object p1

    iput-object p1, p0, Lfx/java/naming/Va;->tag:Ljava/lang/String;

    return-void
.end method
