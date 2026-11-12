.class Lfx/java/naming/ShortTypes;
.super Ljava/lang/Object;
.source "Fields.java"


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
.method constructor <init>()V
    .registers 3

    .line 108
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 109
    const-wide/16 v0, 0x1

    invoke-static {v0, v1}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object v0

    iput-object v0, p0, Lfx/java/naming/ShortTypes;->g:Ljava/lang/Long;

    .line 110
    const/4 v0, 0x2

    invoke-static {v0}, Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;

    move-result-object v0

    iput-object v0, p0, Lfx/java/naming/ShortTypes;->j:Ljava/lang/Byte;

    return-void
.end method


# virtual methods
.method first()Ljava/lang/Long;
    .registers 2

    .line 114
    iget-object v0, p0, Lfx/java/naming/ShortTypes;->g:Ljava/lang/Long;

    return-object v0
.end method

.method none()Z
    .registers 2

    .line 122
    iget-object v0, p0, Lfx/java/naming/ShortTypes;->i:Ljava/util/Iterator;

    if-nez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method second()Ljava/lang/Byte;
    .registers 2

    .line 118
    iget-object v0, p0, Lfx/java/naming/ShortTypes;->j:Ljava/lang/Byte;

    return-object v0
.end method
