.class Lfx/java/naming/Va;
.super Ljava/lang/Object;
.source "Members.java"


# instance fields
.field tag:Ljava/lang/String;


# direct methods
.method constructor <init>()V
    .registers 1

    .line 146
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method h(Ljava/lang/String;)V
    .registers 2
    .param p1, "t"    # Ljava/lang/String;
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

    .line 151
    return-void
.end method

.method varargs setTag([Ljava/lang/String;)V
    .registers 4
    .param p1, "tags"    # [Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "tags"
        }
    .end annotation

    .line 154
    array-length v0, p1

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    iput-object v0, p0, Lfx/java/naming/Va;->tag:Ljava/lang/String;

    .line 155
    return-void
.end method
