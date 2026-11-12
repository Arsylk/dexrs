.class Lfx/java/naming/Box;
.super Ljava/lang/Object;
.source "Members.java"


# static fields
.field private static total:I


# instance fields
.field private value:Ljava/lang/String;


# direct methods
.method constructor <init>()V
    .registers 1

    .line 49
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method static c()I
    .registers 1

    .line 62
    sget v0, Lfx/java/naming/Box;->total:I

    return v0
.end method

.method static d(I)V
    .registers 1
    .param p0, "t"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "t"
        }
    .end annotation

    .line 66
    sput p0, Lfx/java/naming/Box;->total:I

    .line 67
    return-void
.end method


# virtual methods
.method a()Ljava/lang/String;
    .registers 2

    .line 54
    iget-object v0, p0, Lfx/java/naming/Box;->value:Ljava/lang/String;

    return-object v0
.end method

.method b(Ljava/lang/String;)V
    .registers 2
    .param p1, "v"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "v"
        }
    .end annotation

    .line 58
    iput-object p1, p0, Lfx/java/naming/Box;->value:Ljava/lang/String;

    .line 59
    return-void
.end method
