.class Lfx/java/naming/StaticBase;
.super Ljava/lang/Object;
.source "Fields.java"


# static fields
.field static c:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 33
    const-string v0, "S.c"

    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    sput-object v0, Lfx/java/naming/StaticBase;->c:Ljava/lang/String;

    return-void
.end method

.method constructor <init>()V
    .registers 1

    .line 32
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method
