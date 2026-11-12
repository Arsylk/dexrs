.class Lfx/java/naming/ShortTypes;
.super Ljava/lang/Object;
.source "SourceFile"


# instance fields
.field g:Ljava/lang/Long;

.field i:Ljava/util/Iterator;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/Iterator<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
.end field

.field j:Ljava/lang/Byte;


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 108
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    const-wide/16 v0, 0x1

    .line 109
    invoke-static {v0, v1}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object v0

    iput-object v0, p0, Lfx/java/naming/ShortTypes;->g:Ljava/lang/Long;

    const/4 v0, 0x2

    .line 110
    invoke-static {v0}, Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;

    move-result-object v0

    iput-object v0, p0, Lfx/java/naming/ShortTypes;->j:Ljava/lang/Byte;

    return-void
.end method


# virtual methods
.method public first()Ljava/lang/Long;
    .registers 1

    .line 114
    iget-object p0, p0, Lfx/java/naming/ShortTypes;->g:Ljava/lang/Long;

    return-object p0
.end method

.method public none()Z
    .registers 1

    .line 122
    iget-object p0, p0, Lfx/java/naming/ShortTypes;->i:Ljava/util/Iterator;

    if-nez p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public second()Ljava/lang/Byte;
    .registers 1

    .line 118
    iget-object p0, p0, Lfx/java/naming/ShortTypes;->j:Ljava/lang/Byte;

    return-object p0
.end method
