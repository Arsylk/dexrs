# A nested class of the Kotlin unit without metadata that stores its captures before
# `BroadcastReceiver()`, as kotlinc writes them for an anonymous object.
.class public final Lfx/kotlin/basics/Account$Receiver;
.super Landroid/content/BroadcastReceiver;
.source "Basics.kt"
# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/basics/Account;
.end annotation
.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Receiver"
.end annotation
# instance fields
.field public final count:I
# direct methods
.method public constructor <init>(I)V
    .registers 2
    iput p1, p0, Lfx/kotlin/basics/Account$Receiver;->count:I
    invoke-direct {p0}, Landroid/content/BroadcastReceiver;-><init>()V
    return-void
.end method
# virtual methods
.method public onReceive(Landroid/content/Context;Landroid/content/Intent;)V
    .registers 3
    return-void
.end method
