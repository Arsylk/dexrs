.class public final Lt;
.super Ljava/lang/Object;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"

# interfaces
.implements Ljava/io/Serializable;


# static fields
.field public static final a:Lt;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 1
    new-instance v0, Lt;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    sput-object v0, Lt;->a:Lt;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final hashCode()I
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "EmptyCoroutineContext"

    .line 2
    .line 3
    return-object p0
.end method
